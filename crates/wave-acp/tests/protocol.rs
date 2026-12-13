#![expect(
    clippy::unwrap_used,
    reason = "Fixture setup errors must fail the test"
)]

use std::time::Duration;
use wave_acp::{Launch, McpServer, Request, run};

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
        prefer_read_only: false,
        steer: None,
        launch: Launch::INHERIT,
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
        prefer_read_only: false,
        steer: None,
        launch: Launch::INHERIT,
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
        prefer_read_only: false,
        steer: None,
        launch: Launch::INHERIT,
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
            prefer_read_only: false,
            steer: None,
            launch: Launch::INHERIT,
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
            prefer_read_only: false,
            steer: None,
            launch: Launch::INHERIT,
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

#[test]
fn filtered_environment_drops_secrets_but_keeps_allowlisted_and_explicit_values() {
    use wave_acp::{EnvPolicy, child_environment};
    let parent = || {
        vec![
            ("PATH".to_string(), "/bin".to_string()),
            ("HOME".to_string(), "/home/u".to_string()),
            ("OPENAI_API_KEY".to_string(), "k1".to_string()),
            ("GITHUB_TOKEN".to_string(), "t1".to_string()),
            ("SSH_AUTH_SOCK".to_string(), "/tmp/s".to_string()),
            ("GEMINI_API_KEY".to_string(), "g1".to_string()),
        ]
    };
    let env = vec![("MODE".to_string(), "x".to_string())];
    let pass = vec!["GEMINI_API_KEY".to_string()];
    let filtered = child_environment(
        &Launch {
            env_policy: EnvPolicy::Filtered,
            env: &env,
            pass_env: &pass,
            auth_method: None,
        },
        parent(),
    );
    let names: Vec<&str> = filtered.iter().map(|(n, _)| n.as_str()).collect();
    assert!(names.contains(&"PATH") && names.contains(&"HOME"));
    assert!(names.contains(&"GEMINI_API_KEY") && names.contains(&"MODE"));
    assert!(!names.contains(&"OPENAI_API_KEY"));
    assert!(!names.contains(&"GITHUB_TOKEN"));
    assert!(!names.contains(&"SSH_AUTH_SOCK"));

    let inherited = child_environment(&Launch::INHERIT, parent());
    assert_eq!(inherited.len(), 6);
}

#[tokio::test]
async fn agent_stderr_is_reported_when_it_exits_before_answering() {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("crash.py");
    std::fs::write(
        &script,
        "import sys\nsys.stderr.write('adapter failed: login required\\n')\nsys.stderr.flush()\n",
    )
    .unwrap();
    let args = vec!["python3".into(), script.to_string_lossy().into_owned()];
    let error = run(Request {
        command: &args,
        cwd: dir.path(),
        prompt: "test",
        model: "",
        approved_tools: &[],
        mcp_servers: &[],
        timeout: Duration::from_secs(5),
        output_limit: 1000,
        prefer_read_only: false,
        steer: None,
        launch: Launch::INHERIT,
    })
    .await
    .err()
    .unwrap();
    assert!(
        error.to_string().contains("adapter failed: login required"),
        "{error}"
    );
}

#[tokio::test]
async fn agent_stderr_written_after_stdout_closes_is_reported() {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("crash.py");
    std::fs::write(
        &script,
        "import os, sys, time\nos.close(1)\ntime.sleep(0.3)\nsys.stderr.write('adapter failed: login required\\n')\nsys.stderr.flush()\n",
    )
    .unwrap();
    let args = vec!["python3".into(), script.to_string_lossy().into_owned()];
    let error = run(Request {
        command: &args,
        cwd: dir.path(),
        prompt: "test",
        model: "",
        approved_tools: &[],
        mcp_servers: &[],
        timeout: Duration::from_secs(5),
        output_limit: 1000,
        prefer_read_only: false,
        steer: None,
        launch: Launch::INHERIT,
    })
    .await
    .err()
    .unwrap();
    assert!(
        error.to_string().contains("adapter failed: login required"),
        "{error}"
    );
}

#[tokio::test]
async fn filtered_launch_hides_secrets_from_the_agent_process() {
    use wave_acp::EnvPolicy;
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("env.py");
    std::fs::write(&script, r#"import sys,json,os
for line in sys.stdin:
 r=json.loads(line);m=r.get('method')
 if m=='initialize':v={'protocolVersion':1}
 elif m=='session/new':v={'sessionId':'s1'}
 elif m=='session/prompt':
  seen='leak' if os.environ.get('WAVE_TEST_SECRET_TOKEN') else 'clean'
  print(json.dumps({'jsonrpc':'2.0','method':'session/update','params':{'sessionId':'s1','update':{'sessionUpdate':'agent_message_chunk','content':{'type':'text','text':seen+':'+os.environ.get('WAVE_TEST_MODE','')}}}}),flush=True)
  v={'stopReason':'end_turn'}
 else:v={}
 if 'id' in r:print(json.dumps({'jsonrpc':'2.0','id':r['id'],'result':v}),flush=True)
"#).unwrap();
    let args = vec!["python3".into(), script.to_string_lossy().into_owned()];
    let env = vec![("WAVE_TEST_MODE".to_string(), "on".to_string())];
    let output = run(Request {
        command: &args,
        cwd: dir.path(),
        prompt: "test",
        model: "",
        approved_tools: &[],
        mcp_servers: &[],
        timeout: Duration::from_secs(5),
        output_limit: 1000,
        prefer_read_only: false,
        steer: None,
        launch: Launch {
            env_policy: EnvPolicy::Filtered,
            env: &env,
            pass_env: &[],
            auth_method: None,
        },
    })
    .await
    .unwrap()
    .output;
    assert_eq!(output, "clean:on");
}

const AUTH_AGENT: &str = r#"import sys,json
authed=False
for line in sys.stdin:
 r=json.loads(line);m=r.get('method')
 if m=='initialize':v={'protocolVersion':1,'authMethods':[{'id':'oauth-personal','name':'Login'}]}
 elif m=='authenticate':
  authed=True;v={}
 elif m=='session/new':
  if not authed:
   print(json.dumps({'jsonrpc':'2.0','id':r['id'],'error':{'code':-32000,'message':'Authentication required'}}),flush=True)
   continue
  v={'sessionId':'s1'}
 elif m=='session/prompt':
  print(json.dumps({'jsonrpc':'2.0','method':'session/update','params':{'sessionId':'s1','update':{'sessionUpdate':'agent_message_chunk','content':{'type':'text','text':'ok'}}}}),flush=True)
  v={'stopReason':'end_turn','usage':{'inputTokens':12,'outputTokens':7}}
 else:v={}
 if 'id' in r:print(json.dumps({'jsonrpc':'2.0','id':r['id'],'result':v}),flush=True)
"#;

#[tokio::test]
async fn authenticates_with_the_configured_method_and_reports_usage() {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("auth.py");
    std::fs::write(&script, AUTH_AGENT).unwrap();
    let args = vec!["python3".into(), script.to_string_lossy().into_owned()];
    let request = |auth_method| Request {
        command: &args,
        cwd: dir.path(),
        prompt: "test",
        model: "",
        approved_tools: &[],
        mcp_servers: &[],
        timeout: Duration::from_secs(5),
        output_limit: 1000,
        prefer_read_only: false,
        steer: None,
        launch: Launch {
            env_policy: wave_acp::EnvPolicy::Inherit,
            env: &[],
            pass_env: &[],
            auth_method,
        },
    };
    let response = run(request(Some("oauth-personal"))).await.unwrap();
    assert_eq!(response.output, "ok");
    let usage = response.usage.unwrap();
    assert_eq!((usage.input_tokens, usage.output_tokens), (12, 7));

    let missing = run(request(None)).await.err().unwrap();
    assert!(
        matches!(missing, wave_acp::Error::AuthRequired(_)),
        "{missing}"
    );
    let unknown = run(request(Some("other"))).await.err().unwrap();
    assert!(
        unknown.to_string().contains("does not advertise"),
        "{unknown}"
    );
}

#[tokio::test]
async fn timeout_sends_session_cancel_before_terminating_the_agent() {
    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("cancelled");
    let script = dir.path().join("slow.py");
    std::fs::write(
        &script,
        format!(
            r#"import sys,json,pathlib
for line in sys.stdin:
 r=json.loads(line);m=r.get('method')
 if m=='session/cancel':
  pathlib.Path({marker:?}).write_text('yes');continue
 if m=='initialize':v={{'protocolVersion':1}}
 elif m=='session/new':v={{'sessionId':'s1'}}
 elif m=='session/prompt':continue
 else:v={{}}
 if 'id' in r:print(json.dumps({{'jsonrpc':'2.0','id':r['id'],'result':v}}),flush=True)
"#
        ),
    )
    .unwrap();
    let args = vec!["python3".into(), script.to_string_lossy().into_owned()];
    let error = run(Request {
        command: &args,
        cwd: dir.path(),
        prompt: "test",
        model: "",
        approved_tools: &[],
        mcp_servers: &[],
        timeout: Duration::from_millis(800),
        output_limit: 1000,
        prefer_read_only: false,
        steer: None,
        launch: Launch::INHERIT,
    })
    .await
    .err()
    .unwrap();
    assert!(matches!(error, wave_acp::Error::Timeout), "{error}");
    assert!(marker.exists());
}

#[test]
fn npx_prepare_args_cover_the_adapter_package_and_skip_unsafe_forms() {
    use wave_acp::npx_prepare_args;
    let owned = |parts: &[&str]| parts.iter().map(|p| (*p).to_string()).collect::<Vec<_>>();
    assert_eq!(
        npx_prepare_args(&owned(&["npx", "--yes", "@scope/adapter", "--acp"])).unwrap(),
        owned(&["--yes", "--package=@scope/adapter", "--call", "exit 0"])
    );
    assert!(npx_prepare_args(&owned(&["gemini", "--acp"])).is_none());
    assert!(npx_prepare_args(&owned(&["npx", "--no-install", "pkg"])).is_none());
    assert!(npx_prepare_args(&owned(&["npx", "-p", "pkg", "bin"])).is_none());
    assert!(npx_prepare_args(&owned(&["npx", "--call", "x"])).is_none());
    assert!(npx_prepare_args(&owned(&["npx", "--yes"])).is_none());
}

#[cfg(unix)]
#[tokio::test]
async fn npx_adapters_are_prepared_before_the_handshake_and_failures_are_reported() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("prepared");
    let npx = dir.path().join("npx");
    std::fs::write(
        &npx,
        format!(
            r#"#!/usr/bin/env python3
import sys,json,pathlib
if '--call' in sys.argv:
 if 'broken' in ' '.join(sys.argv):
  sys.stderr.write('npm error code E404\n');sys.exit(1)
 pathlib.Path({marker:?}).write_text(' '.join(sys.argv[1:]));sys.exit(0)
for line in sys.stdin:
 r=json.loads(line);m=r.get('method')
 if m=='initialize':v={{'protocolVersion':1}}
 elif m=='session/new':v={{'sessionId':'s1'}}
 elif m=='session/prompt':
  print(json.dumps({{'jsonrpc':'2.0','method':'session/update','params':{{'sessionId':'s1','update':{{'sessionUpdate':'agent_message_chunk','content':{{'type':'text','text':'ready'}}}}}}}}),flush=True)
  v={{'stopReason':'end_turn'}}
 else:v={{}}
 if 'id' in r:print(json.dumps({{'jsonrpc':'2.0','id':r['id'],'result':v}}),flush=True)
"#
        ),
    )
    .unwrap();
    std::fs::set_permissions(&npx, std::fs::Permissions::from_mode(0o755)).unwrap();
    let program = npx.to_string_lossy().into_owned();
    let good = vec![program.clone(), "--yes".into(), "adapter-pkg".into()];
    let response = run(Request {
        command: &good,
        cwd: dir.path(),
        prompt: "test",
        model: "",
        approved_tools: &[],
        mcp_servers: &[],
        timeout: Duration::from_secs(5),
        output_limit: 1000,
        prefer_read_only: false,
        steer: None,
        launch: Launch::INHERIT,
    })
    .await
    .unwrap();
    assert_eq!(response.output, "ready");
    assert_eq!(
        std::fs::read_to_string(&marker).unwrap(),
        "--yes --package=adapter-pkg --call exit 0"
    );

    let broken = vec![program, "--yes".into(), "broken-pkg".into()];
    let error = run(Request {
        command: &broken,
        cwd: dir.path(),
        prompt: "test",
        model: "",
        approved_tools: &[],
        mcp_servers: &[],
        timeout: Duration::from_secs(5),
        output_limit: 1000,
        prefer_read_only: false,
        steer: None,
        launch: Launch::INHERIT,
    })
    .await
    .err()
    .unwrap();
    assert!(
        error.to_string().contains("adapter package not found"),
        "{error}"
    );
}

#[test]
fn parses_models_from_config_options_groups_and_legacy_state() {
    use wave_acp::parse_models;
    let modern = serde_json::json!({
        "sessionId": "s1",
        "configOptions": [
            {"id": "mode", "category": "mode", "options": [{"value": "plan", "name": "Plan"}]},
            {"id": "model", "category": "model", "currentValue": "b", "options": [
                {"value": "a", "name": "Alpha"},
                {"group": "g", "name": "Group", "options": [{"value": "b", "name": "Beta"}]}
            ]}
        ]
    });
    let models = parse_models(&modern);
    assert_eq!(models.len(), 2);
    assert_eq!(models[0].id, "a");
    assert!(!models[0].current);
    assert_eq!(models[1].name, "Beta");
    assert!(models[1].current);

    let legacy = serde_json::json!({
        "sessionId": "s1",
        "models": {"currentModelId": "x", "availableModels": [{"modelId": "x", "name": "X"}, {"modelId": "y"}]}
    });
    let models = parse_models(&legacy);
    assert_eq!(models.len(), 2);
    assert!(models[0].current);
    assert_eq!(models[1].name, "y");
    assert!(parse_models(&serde_json::json!({"sessionId": "s1"})).is_empty());
}

#[tokio::test]
async fn discovers_models_without_sending_a_prompt() {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("models.py");
    std::fs::write(&script, r#"import sys,json
for line in sys.stdin:
 r=json.loads(line);m=r.get('method')
 if m=='initialize':v={'protocolVersion':1}
 elif m=='session/new':v={'sessionId':'s1','models':{'currentModelId':'fast','availableModels':[{'modelId':'fast','name':'Fast'},{'modelId':'deep','name':'Deep'}]}}
 elif m=='session/prompt':sys.exit(3)
 else:v={}
 if 'id' in r:print(json.dumps({'jsonrpc':'2.0','id':r['id'],'result':v}),flush=True)
"#).unwrap();
    let args = vec!["python3".into(), script.to_string_lossy().into_owned()];
    let models = wave_acp::discover_models(Request {
        command: &args,
        cwd: dir.path(),
        prompt: "",
        model: "",
        approved_tools: &[],
        mcp_servers: &[],
        timeout: Duration::from_secs(5),
        output_limit: 1000,
        prefer_read_only: false,
        steer: None,
        launch: Launch::INHERIT,
    })
    .await
    .unwrap();
    assert_eq!(
        models.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
        vec!["fast", "deep"]
    );
    assert!(models[0].current);
}

#[test]
fn chooses_a_read_only_mode_from_modes_or_config_options() {
    use wave_acp::{ModeChoice, choose_read_only_mode};
    let modes = serde_json::json!({
        "sessionId": "s1",
        "modes": {"availableModes": [{"id": "default"}, {"id": "Plan"}, {"id": "read-only"}]}
    });
    assert_eq!(
        choose_read_only_mode(&modes),
        Some(ModeChoice::Mode("read-only".into()))
    );
    let config = serde_json::json!({
        "sessionId": "s1",
        "configOptions": [{"id": "approval", "category": "mode", "options": [
            {"value": "auto", "name": "Auto"}, {"value": "ask", "name": "Ask"}
        ]}]
    });
    assert_eq!(
        choose_read_only_mode(&config),
        Some(ModeChoice::ConfigOption {
            config_id: "approval".into(),
            value: "ask".into()
        })
    );
    let none =
        serde_json::json!({"sessionId": "s1", "modes": {"availableModes": [{"id": "auto"}]}});
    assert_eq!(choose_read_only_mode(&none), None);
    assert_eq!(
        choose_read_only_mode(&serde_json::json!({"sessionId": "s1"})),
        None
    );
}

#[tokio::test]
async fn read_only_preference_sets_the_mode_only_when_requested_and_available() {
    let dir = tempfile::tempdir().unwrap();
    let seen = dir.path().join("modes.txt");
    let script = dir.path().join("modes.py");
    std::fs::write(
        &script,
        format!(
            r#"import sys,json
for line in sys.stdin:
 r=json.loads(line);m=r.get('method')
 if m=='initialize':v={{'protocolVersion':1}}
 elif m=='session/new':v={{'sessionId':'s1','modes':{{'availableModes':[{{'id':'auto'}},{{'id':'plan'}}]}}}}
 elif m=='session/set_mode':
  open({seen:?},'a').write(r['params']['modeId']+';');v={{}}
 elif m=='session/prompt':v={{'stopReason':'end_turn'}}
 else:v={{}}
 if 'id' in r:print(json.dumps({{'jsonrpc':'2.0','id':r['id'],'result':v}}),flush=True)
"#
        ),
    )
    .unwrap();
    let args = vec!["python3".into(), script.to_string_lossy().into_owned()];
    let request = |prefer_read_only| Request {
        command: &args,
        cwd: dir.path(),
        prompt: "test",
        model: "",
        approved_tools: &[],
        mcp_servers: &[],
        timeout: Duration::from_secs(5),
        output_limit: 1000,
        prefer_read_only,
        steer: None,
        launch: Launch::INHERIT,
    };
    run(request(false)).await.unwrap();
    assert!(!seen.exists());
    run(request(true)).await.unwrap();
    assert_eq!(std::fs::read_to_string(&seen).unwrap(), "plan;");
}

#[tokio::test]
async fn a_rejected_session_load_is_reported_as_a_resume_failure() {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("load.py");
    std::fs::write(&script, r#"import sys,json
for line in sys.stdin:
 r=json.loads(line);m=r.get('method')
 if m=='initialize':v={'protocolVersion':1,'agentCapabilities':{'loadSession':True}}
 elif m=='session/load':
  print(json.dumps({'jsonrpc':'2.0','id':r['id'],'error':{'code':-32603,'message':'unknown session'}}),flush=True)
  continue
 else:v={}
 if 'id' in r:print(json.dumps({'jsonrpc':'2.0','id':r['id'],'result':v}),flush=True)
"#).unwrap();
    let args = vec!["python3".into(), script.to_string_lossy().into_owned()];
    let error = wave_acp::resume(
        Request {
            command: &args,
            cwd: dir.path(),
            prompt: "test",
            model: "",
            approved_tools: &[],
            mcp_servers: &[],
            timeout: Duration::from_secs(5),
            output_limit: 1000,
            prefer_read_only: false,
            steer: None,
            launch: Launch::INHERIT,
        },
        "gone",
    )
    .await
    .err()
    .unwrap();
    assert!(
        matches!(error, wave_acp::Error::ResumeFailed(ref m) if m.contains("unknown session")),
        "{error}"
    );
}

const STEER_AGENT: &str = r#"import sys,json,time
for line in sys.stdin:
 r=json.loads(line);m=r.get('method')
 if m=='initialize':
  v={'protocolVersion':1}
  if SUPPORTED:v['_meta']={'steering':{'supported':True}}
 elif m=='session/new':v={'sessionId':'s1'}
 elif m=='session/prompt':
  print(json.dumps({'jsonrpc':'2.0','method':'session/update','params':{'sessionId':'s1','update':{'sessionUpdate':'usage_update','used':4200,'size':10000}}}),flush=True)
  if SUPPORTED:
   steer=json.loads(sys.stdin.readline())
   assert steer['method']=='_session/steering'
   text=steer['params']['prompt'][0]['text']
   print(json.dumps({'jsonrpc':'2.0','id':steer['id'],'result':{'outcome':'injected'}}),flush=True)
   print(json.dumps({'jsonrpc':'2.0','method':'session/update','params':{'sessionId':'s1','update':{'sessionUpdate':'agent_message_chunk','content':{'type':'text','text':'steered:'+text}}}}),flush=True)
  else:
   time.sleep(1.0)
   print(json.dumps({'jsonrpc':'2.0','method':'session/update','params':{'sessionId':'s1','update':{'sessionUpdate':'agent_message_chunk','content':{'type':'text','text':'plain'}}}}),flush=True)
  v={'stopReason':'end_turn'}
 else:v={}
 if 'id' in r:print(json.dumps({'jsonrpc':'2.0','id':r['id'],'result':v}),flush=True)
"#;

async fn steered_run(supported: bool) -> (String, Option<(u64, u64)>, wave_acp::SteerOutcome) {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("steer.py");
    std::fs::write(
        &script,
        format!(
            "SUPPORTED={}\n{STEER_AGENT}",
            if supported { "True" } else { "False" }
        ),
    )
    .unwrap();
    let args = vec!["python3".into(), script.to_string_lossy().into_owned()];
    let (sender, mut receiver) = tokio::sync::mpsc::channel(2);
    let operation = run(Request {
        command: &args,
        cwd: dir.path(),
        prompt: "go",
        model: "",
        approved_tools: &[],
        mcp_servers: &[],
        timeout: Duration::from_secs(5),
        output_limit: 1000,
        prefer_read_only: false,
        steer: Some(&mut receiver),
        launch: Launch::INHERIT,
    });
    let steering = async {
        tokio::time::sleep(Duration::from_millis(400)).await;
        let (reply, outcome) = tokio::sync::oneshot::channel();
        sender
            .send(wave_acp::SteerCommand {
                text: "use the other file".into(),
                reply,
            })
            .await
            .unwrap();
        outcome.await.unwrap()
    };
    let (response, outcome) = tokio::join!(operation, steering);
    let response = response.unwrap();
    (
        response.output,
        response.context.map(|c| (c.used, c.size)),
        outcome,
    )
}

#[tokio::test]
async fn steering_is_injected_during_a_turn_when_the_agent_advertises_it() {
    let (output, context, outcome) = steered_run(true).await;
    assert_eq!(output, "steered:use the other file");
    assert_eq!(context, Some((4200, 10_000)));
    assert!(
        matches!(outcome, wave_acp::SteerOutcome::Injected),
        "{outcome:?}"
    );
}

#[tokio::test]
async fn steering_is_refused_without_the_capability_and_the_turn_still_completes() {
    let (output, context, outcome) = steered_run(false).await;
    assert_eq!(output, "plain");
    assert_eq!(context, Some((4200, 10_000)));
    assert!(
        matches!(outcome, wave_acp::SteerOutcome::Unsupported(_)),
        "{outcome:?}"
    );
}

#[tokio::test]
async fn native_fork_creates_a_new_session_and_requires_the_advertised_capability() {
    let dir = tempfile::tempdir().unwrap();
    for (capabilities, expected) in [
        ("{}", None),
        (
            "{'sessionCapabilities':{'fork':{}}}",
            Some("continued forked-1"),
        ),
    ] {
        let script = dir.path().join("fork.py");
        std::fs::write(
            &script,
            format!(
                r#"import sys,json
for line in sys.stdin:
 r=json.loads(line);m=r.get('method')
 if m=='initialize':v={{'protocolVersion':1,'agentCapabilities':{capabilities}}}
 elif m=='session/fork':v={{'sessionId':'forked-1'}}
 elif m=='session/prompt':
  print(json.dumps({{'jsonrpc':'2.0','method':'session/update','params':{{'sessionId':r['params']['sessionId'],'update':{{'sessionUpdate':'agent_message_chunk','content':{{'type':'text','text':'continued '+r['params']['sessionId']}}}}}}}}),flush=True)
  v={{'stopReason':'end_turn'}}
 else:v={{}}
 if 'id' in r:print(json.dumps({{'jsonrpc':'2.0','id':r['id'],'result':v}}),flush=True)
"#
            ),
        )
        .unwrap();
        let args = vec!["python3".into(), script.to_string_lossy().into_owned()];
        let (sender, _updates) = tokio::sync::mpsc::channel(16);
        let result = wave_acp::fork_with_updates(
            Request {
                command: &args,
                cwd: dir.path(),
                prompt: "test",
                model: "",
                approved_tools: &[],
                mcp_servers: &[],
                timeout: Duration::from_secs(5),
                output_limit: 1000,
                prefer_read_only: false,
                steer: None,
                launch: Launch::INHERIT,
            },
            "origin",
            sender,
        )
        .await;
        match expected {
            Some(output) => {
                let response = result.unwrap();
                assert_eq!(response.output, output);
                assert_eq!(response.session_id, "forked-1");
            }
            None => assert!(matches!(
                result.err().unwrap(),
                wave_acp::Error::ResumeUnsupported
            )),
        }
    }
}

#[tokio::test]
async fn missing_agent_program_is_named_in_the_error() {
    let dir = tempfile::tempdir().unwrap();
    let command = vec!["waveos-missing-program".to_owned()];
    let error = wave_acp::discover_models(Request {
        command: &command,
        cwd: dir.path(),
        prompt: "",
        model: "",
        approved_tools: &[],
        mcp_servers: &[],
        timeout: Duration::from_secs(5),
        output_limit: 1000,
        prefer_read_only: false,
        steer: None,
        launch: Launch::INHERIT,
    })
    .await
    .unwrap_err()
    .to_string();
    assert!(error.contains("waveos-missing-program"), "{error}");
    assert!(error.contains("PATH"), "{error}");
}
