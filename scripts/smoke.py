import json
import pathlib
import subprocess
import tempfile


def main():
    binaries = pathlib.Path(__file__).resolve().parents[1] / "target" / "release"
    with tempfile.TemporaryDirectory(prefix="waveos-smoke-") as temporary:
        fixture = pathlib.Path(temporary)
        root = fixture / "repository"
        root.mkdir()
        agent = fixture / "agent.py"
        agent.write_text('''import sys,json,pathlib
for line in sys.stdin:
    request=json.loads(line)
    method=request.get("method")
    if method=="initialize":
        result={"protocolVersion":1}
    elif method=="session/new":
        result={"sessionId":"smoke-session"}
    elif method=="session/prompt":
        text=request["params"]["prompt"][0]["text"]
        target="isolated.txt" if "Task: TASK-2" in text else "result.txt"
        pathlib.Path(target).write_text("verified")
        print(json.dumps({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"smoke-session","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Created the requested fixture file"}}}}),flush=True)
        result={"stopReason":"end_turn"}
    else:
        result={}
    if "id" in request:
        print(json.dumps({"jsonrpc":"2.0","id":request["id"],"result":result}),flush=True)
''')

        def execute(command, **options):
            result = subprocess.run(command, cwd=root, capture_output=True, text=True, timeout=30, **options)
            if result.returncode:
                raise RuntimeError(result.stderr or result.stdout)
            return result.stdout

        def wave(*arguments):
            return execute([str(binaries / "wave"), "--root", str(root), *arguments])

        execute(["git", "init", "--quiet"])
        wave("init")
        wave("config", "set", "policy.strict_budget", "false")
        wave("config", "set", "models.deep.command", json.dumps(["python3", str(agent)]))
        wave("task", "add", "implement result", "--id", "TASK-1", "--verify", json.dumps(["python3", "-c", "from pathlib import Path; assert Path('result.txt').read_text() == 'verified'"]))
        first = json.loads(wave("task", "run", "TASK-1"))
        assert first["state"] == "Done"
        events = json.loads(wave("task", "events", "TASK-1"))
        assert len([event for event in events if event["kind"] == "evidence"]) == 2
        execute(["git", "add", "waveos.toml", ".gitignore", "result.txt"])
        execute(["git", "-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid", "commit", "-m", "initial"])
        wave("task", "add", "implement isolated result", "--id", "TASK-2", "--mode", "worktree", "--verify", json.dumps(["python3", "-c", "from pathlib import Path; assert Path('isolated.txt').read_text() == 'verified'"]))
        second = json.loads(wave("task", "run", "TASK-2"))
        assert second["state"] == "Done"
        assert not (root / "isolated.txt").exists()
        assert (pathlib.Path(second["workspace"]) / "isolated.txt").read_text() == "verified"
        assert "TASK-1" in wave("board", "--once")
        assert json.loads(wave("route", "update checkboxes"))["tier"] == "fast"
        assert json.loads(wave("budget"))["acp_accounting"].startswith("unavailable")
        requests = "\n".join(json.dumps({"method": method}) for method in ["ping", "status", "shutdown"]) + "\n"
        output = execute([str(binaries / "wave-daemon"), "--root", str(root), "--stdio"], input=requests)
        responses = [json.loads(line) for line in output.splitlines()]
        assert len(responses) == 3
        assert all(task["state"] == "Done" for task in responses[1]["tasks"])
        assert (root / ".waveos/memory/TASK-1.md").exists()
        print("PASS: release CLI, branch task, isolated worktree task, evidence, routing, board, budget, memory and stdio daemon")


if __name__ == "__main__":
    main()
