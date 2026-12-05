#![expect(
    clippy::unwrap_used,
    reason = "Fixture setup errors must fail the test"
)]

use std::time::Duration;
use wave_acp::{McpServer, Request, run};

#[tokio::test]
async fn performs_initialize_new_and_prompt_handshake() {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("agent.py");
    std::fs::write(&script, r#"import sys,json
for line in sys.stdin:
 r=json.loads(line)
 m=r.get('method')
 if m=='initialize': v={'protocolVersion':1,'agentCapabilities':{}}
 elif m=='session/new': v={'sessionId':'s1'}
 elif m=='session/prompt':
  print(json.dumps({'jsonrpc':'2.0','method':'session/update','params':{'sessionId':'s1','update':{'sessionUpdate':'agent_message_chunk','content':{'type':'text','text':'done'}}}}),flush=True)
  v={'stopReason':'end_turn'}
 else: v={}
 if 'id' in r: print(json.dumps({'jsonrpc':'2.0','id':r['id'],'result':v}),flush=True)
"#).unwrap();
    let args = vec!["python3".into(), script.to_string_lossy().into_owned()];
    let result = run(Request {
        command: &args,
        cwd: dir.path(),
        prompt: "test",
        model: "",
        approved_tools: &[],
        mcp_servers: &[],
        timeout: Duration::from_secs(5),
        output_limit: 1000,
    })
    .await
    .unwrap();
    assert_eq!(result.output, "done");
}

#[tokio::test]
async fn tool_approval_survives_ephemeral_call_ids_and_is_used_once() {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("permission.py");
    std::fs::write(&script,r#"import sys,json,time,pathlib
for line in sys.stdin:
 r=json.loads(line);m=r.get('method')
 if m=='initialize':v={'protocolVersion':1}
 elif m=='session/new':v={'sessionId':'s1'}
 elif m=='session/prompt':
  print(json.dumps({'jsonrpc':'2.0','id':99,'method':'session/request_permission','params':{'sessionId':'s1','toolCall':{'toolCallId':str(time.time_ns()),'title':'write result','kind':'edit','rawInput':{'path':'result.txt','content':'done'}},'options':[{'optionId':'once','kind':'allow_once','name':'Allow once'}]}}),flush=True)
  approval=json.loads(sys.stdin.readline())
  if approval.get('result',{}).get('outcome',{}).get('outcome')=='selected':pathlib.Path('result.txt').write_text('done')
  v={'stopReason':'end_turn'}
 else:v={}
 if 'id' in r:print(json.dumps({'jsonrpc':'2.0','id':r['id'],'result':v}),flush=True)
"#).unwrap();
    let args = vec!["python3".into(), script.to_string_lossy().into_owned()];
    let request = |approved_tools| Request {
        command: &args,
        cwd: dir.path(),
        prompt: "test",
        model: "",
        approved_tools,
        mcp_servers: &[],
        timeout: Duration::from_secs(5),
        output_limit: 1000,
    };
    let error = run(request(&[])).await.err().unwrap();
    let hash = match error {
        wave_acp::Error::Permission { hash, .. } => hash,
        other => panic!("{other}"),
    };
    assert!(!dir.path().join("result.txt").exists());
    run(request(&[hash])).await.unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.path().join("result.txt")).unwrap(),
        "done"
    );
}

#[tokio::test]
async fn passes_configured_mcp_servers_to_session_new() {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("mcp-agent.py");
    std::fs::write(&script, r#"import sys,json
seen=[]
for line in sys.stdin:
 r=json.loads(line)
 m=r.get('method')
 if m=='initialize': v={'protocolVersion':1,'agentCapabilities':{}}
 elif m=='session/new':
  seen=r.get('params',{}).get('mcpServers',[])
  v={'sessionId':'s1'}
 elif m=='session/prompt':
  print(json.dumps({'jsonrpc':'2.0','method':'session/update','params':{'sessionId':'s1','update':{'sessionUpdate':'agent_message_chunk','content':{'type':'text','text':json.dumps(seen)}}}}),flush=True)
  v={'stopReason':'end_turn'}
 else: v={}
 if 'id' in r: print(json.dumps({'jsonrpc':'2.0','id':r['id'],'result':v}),flush=True)
"#).unwrap();
    let args = vec!["python3".into(), script.to_string_lossy().into_owned()];
    let servers = vec![
        McpServer::Stdio {
            name: "docs".into(),
            command: "npx".into(),
            args: vec!["-y".into(), "docs-mcp".into()],
            env: vec![("API_KEY".into(), "val".into())],
        },
        McpServer::Http {
            name: "remote".into(),
            url: "https://example.invalid/mcp".into(),
            headers: vec![("Authorization".into(), "Bearer tok".into())],
        },
    ];
    let result = run(Request {
        command: &args,
        cwd: dir.path(),
        prompt: "test",
        model: "",
        approved_tools: &[],
        mcp_servers: &servers,
        timeout: Duration::from_secs(5),
        output_limit: 4000,
    })
    .await
    .unwrap();
    let received: serde_json::Value = serde_json::from_str(&result.output).unwrap();
    let list = received.as_array().unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0]["name"], "docs");
    assert_eq!(list[0]["command"], "npx");
    assert_eq!(list[1]["name"], "remote");
    assert_eq!(list[1]["type"], "http");
}

#[tokio::test]
async fn slow_update_consumers_apply_backpressure_instead_of_losing_updates() {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("burst.py");
    std::fs::write(&script, r#"import sys,json
for line in sys.stdin:
 r=json.loads(line);m=r.get('method')
 if m=='initialize':v={'protocolVersion':1}
 elif m=='session/new':v={'sessionId':'s1'}
 elif m=='session/prompt':
  for n in range(200):
   print(json.dumps({'jsonrpc':'2.0','method':'session/update','params':{'sessionId':'s1','update':{'sessionUpdate':'agent_message_chunk','content':{'type':'text','text':str(n)+';'}}}}),flush=True)
  v={'stopReason':'end_turn'}
 else:v={}
 if 'id' in r:print(json.dumps({'jsonrpc':'2.0','id':r['id'],'result':v}),flush=True)
"#).unwrap();
    let args = vec!["python3".into(), script.to_string_lossy().into_owned()];
    let (sender, mut updates) = tokio::sync::mpsc::channel::<serde_json::Value>(1);
    let consumer = tokio::spawn(async move {
        let mut received = Vec::new();
        while let Some(update) = updates.recv().await {
            tokio::time::sleep(Duration::from_millis(1)).await;
            received.push(update["content"]["text"].as_str().unwrap().to_owned());
        }
        received
    });
    wave_acp::run_with_updates(
        Request {
            command: &args,
            cwd: dir.path(),
            prompt: "test",
            model: "",
            approved_tools: &[],
            mcp_servers: &[],
            timeout: Duration::from_secs(20),
            output_limit: 10_000,
        },
        sender,
    )
    .await
    .unwrap();
    let received = consumer.await.unwrap();
    let expected: Vec<String> = (0..200).map(|n| format!("{n};")).collect();
    assert_eq!(received, expected);
}

fn resumable_agent(directory: &std::path::Path, supported: &str) -> Vec<String> {
    let script = directory.join("resume.py");
    std::fs::write(
        &script,
        format!(
            "import sys,json
for line in sys.stdin:
 r=json.loads(line);m=r.get('method')
 if m=='initialize':v={{'protocolVersion':1,'agentCapabilities':{{'loadSession':{supported}}}}}
 elif m=='session/new':v={{'sessionId':'fresh'}}
 elif m=='session/load':
  print(json.dumps({{'jsonrpc':'2.0','method':'session/update','params':{{'sessionId':'old','update':{{'sessionUpdate':'agent_message_chunk','content':{{'type':'text','text':'history'}}}}}}}}),flush=True)
  v=None
 elif m=='session/prompt':
  print(json.dumps({{'jsonrpc':'2.0','method':'session/update','params':{{'sessionId':r['params']['sessionId'],'update':{{'sessionUpdate':'agent_message_chunk','content':{{'type':'text','text':'continued '+r['params']['sessionId']}}}}}}}}),flush=True)
  v={{'stopReason':'end_turn'}}
 else:v={{}}
 if 'id' in r:print(json.dumps({{'jsonrpc':'2.0','id':r['id'],'result':v}}),flush=True)
"
        ),
    )
    .unwrap();
    vec!["python3".into(), script.to_string_lossy().into_owned()]
}

#[tokio::test]
async fn native_resume_requires_the_advertised_capability() {
    let dir = tempfile::tempdir().unwrap();
    for (supported, expected) in [("False", None), ("True", Some("continued old"))] {
        let args = resumable_agent(dir.path(), supported);
        let request = Request {
            command: &args,
            cwd: dir.path(),
            prompt: "test",
            model: "",
            approved_tools: &[],
            mcp_servers: &[],
            timeout: Duration::from_secs(5),
            output_limit: 1000,
        };
        let result = wave_acp::resume(request, "old").await;
        match expected {
            Some(output) => {
                let response = result.unwrap();
                assert_eq!(response.output, output);
                assert!(response.resumable);
            }
            None => assert!(matches!(
                result.err().unwrap(),
                wave_acp::Error::ResumeUnsupported
            )),
        }
    }
}
