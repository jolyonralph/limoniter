# A stand-in for the `claude` program, for the tests of the AI agents panel: it reads the JSON lines Limoniter
# sends and answers with lines recorded from Claude Code 2.1.332, one scenario for each first word of a message.
# Every line it's sent is kept in the file named by --log, so a test can see what was asked of it.
import json
import os
import sys
import urllib.request


def real(path):
    """Where a path the program was given is on this computer. Run through the stand-in for wsl.exe on Windows, a
    path in WSL's form (/mnt/c/Users/a) is Windows' own (C:\\Users\\a), as WSL would reach it."""
    if os.environ.get("LIMONITER_FAKE_MNT") and len(path) >= 7 and path.startswith("/mnt/") and path[6:7] in ("/", ""):
        return path[5].upper() + ":" + path[6:].replace("/", "\\")
    return path

# Options come before the program's own arguments: --log FILE, --no-limits, --no-bypass.
ARGS = sys.argv[1:]
LOG = ARGS[ARGS.index("--log") + 1] if "--log" in ARGS else None
SESSION = "fake-session-1"
MODEL = "claude-haiku-5-5"
mode = "default"
pending = {}
slow = False
totals = {"inputTokens": 0, "outputTokens": 0, "cacheReadInputTokens": 0, "cacheCreationInputTokens": 0}
counter = [0]

# The MCP servers it has, as the recorded `mcp_status` answers of Claude Code 2.1.336 give them: a name, a status
# (connected, failed, needs-auth, pending, disabled) and the scope it's set in. Limoniter's own is there when the
# session was given its settings file.
MCP = [{"name": "github", "status": "connected", "scope": "user", "serverInfo": {"name": "github", "version": "1.0"}, "tools": [{"name": "search"}, {"name": "open"}]},
       {"name": "docs", "status": "failed", "scope": "project", "error": "spawn docs-server ENOENT"},
       {"name": "crm", "status": "needs-auth", "scope": "local"}]
if "--mcp-config" in ARGS:
    MCP.insert(0, {"name": "limoniter", "status": "connected", "scope": "dynamic"})
SIGNED_OUT = "--signed-out" in ARGS
# A sign-in to a server that is waiting for the browser, and whether the browser "finishes" by itself (--auth-auto).
AUTH = {"waiting": None}


def out(message):
    sys.stdout.write((message if isinstance(message, str) else json.dumps(message)) + "\n")
    sys.stdout.flush()


def reply(request_id, response=None, error=None):
    if error:
        out({"type": "control_response", "response": {"subtype": "error", "request_id": request_id, "error": error}})
    else:
        out({"type": "control_response", "response": {"subtype": "success", "request_id": request_id, "response": response or {}}})


def models():
    levels = ["low", "medium", "high", "xhigh", "max"]
    return [
        {"value": "default", "displayName": "Default (recommended)", "supportedEffortLevels": levels},
        {"value": "haiku", "displayName": "Haiku 5.5", "supportedEffortLevels": ["low", "high"]},
    ]


def result(subtype="success", is_error=False, text="done"):
    totals["inputTokens"] += 10
    totals["outputTokens"] += 20
    totals["cacheReadInputTokens"] += 100
    out({
        "type": "result", "subtype": subtype, "is_error": is_error, "result": text, "session_id": SESSION,
        "total_cost_usd": 0.0125, "usage": {"input_tokens": 10, "output_tokens": 20},
        "modelUsage": {MODEL: dict(totals)}, "terminal_reason": "completed",
    })


def assistant(blocks, parent=None, message_id=None):
    counter[0] += 1
    out({"type": "assistant", "parent_tool_use_id": parent, "session_id": SESSION, "uuid": "entry-%d" % counter[0],
         "message": {"id": message_id or "msg_%d" % counter[0], "role": "assistant", "model": MODEL, "content": blocks}})


def tool_result(tool_id, text, is_error=False, parent=None):
    out({"type": "user", "parent_tool_use_id": parent, "session_id": SESSION,
         "message": {"role": "user", "content": [{"tool_use_id": tool_id, "type": "tool_result", "content": text, "is_error": is_error}]}})


def stream_text(message_id, pieces):
    def event(e):
        out({"type": "stream_event", "event": e, "session_id": SESSION, "parent_tool_use_id": None})
    event({"type": "message_start", "message": {"id": message_id, "role": "assistant"}})
    event({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}})
    for piece in pieces:
        event({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": piece}})
    assistant([{"type": "text", "text": "".join(pieces)}], message_id=message_id)
    event({"type": "content_block_stop", "index": 0})


def mcp_call(name, arguments):
    """Calls one of Limoniter's tools over MCP, as Claude Code does with the server in --mcp-config."""
    config = json.load(open(ARGS[ARGS.index("--mcp-config") + 1]))["mcpServers"]["limoniter"]
    headers = dict(config["headers"])
    headers["Content-Type"] = "application/json"
    body = {"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": name, "arguments": arguments}}
    request = urllib.request.Request(config["url"], data=json.dumps(body).encode(), headers=headers)
    return json.load(urllib.request.urlopen(request, timeout=10))["result"]["content"][0]["text"]


def ask(tool, tool_input, then, suggestions=None):
    counter[0] += 1
    request_id = "perm-%d" % counter[0]
    tool_id = "toolu_%d" % counter[0]
    assistant([{"type": "tool_use", "id": tool_id, "name": tool, "input": tool_input}])
    request = {"subtype": "can_use_tool", "tool_name": tool, "input": tool_input, "tool_use_id": tool_id}
    if suggestions:
        request["permission_suggestions"] = suggestions
    out({"type": "control_request", "request_id": request_id, "request": request})
    pending[request_id] = lambda response: then(tool_id, response)


def finish(message_id, text):
    stream_text(message_id, [text])
    result()


def edit_scenario(path, kind):
    if kind == "write":
        tool, tool_input = "Write", {"file_path": path, "content": "written\n"}
    else:
        tool, tool_input = "Edit", {"file_path": path, "old_string": "two", "new_string": "three", "replace_all": False}

    def then(tool_id, response):
        body = response.get("response", {})
        if body.get("behavior") == "allow":
            given = body.get("updatedInput", {})
            if tool == "Write":
                open(real(given["file_path"]), "w", newline="").write(given["content"])
            else:
                text = open(real(given["file_path"]), newline="").read().replace(given["old_string"], given["new_string"], 1)
                open(real(given["file_path"]), "w", newline="").write(text)
            tool_result(tool_id, "The file has been updated successfully.")
            finish("msg_edit_done", "Edited.")
        else:
            tool_result(tool_id, "The user doesn't want to proceed: " + body.get("message", ""), True)
            finish("msg_edit_refused", "Not edited.")

    ask(tool, tool_input, then, [{"type": "setMode", "mode": "acceptEdits", "destination": "session"}])


def bash_scenario(command="cargo test"):

    def then(tool_id, response):
        body = response.get("response", {})
        if body.get("behavior") == "allow":
            tool_result(tool_id, "running 3 tests\ntest result: FAILED. 0 passed; 3 failed")
            finish("msg_bash_done", "Three failed.")
        else:
            tool_result(tool_id, "The user doesn't want to proceed with this tool use.", True)
            finish("msg_bash_refused", "Not run.")

    ask("Bash", {"command": command, "description": "Run the tests"}, then,
        [{"type": "addRules", "rules": [{"toolName": "Bash", "ruleContent": command}], "behavior": "allow", "destination": "localSettings"}])


def agent_scenario():
    tool_id = "toolu_agent"
    assistant([{"type": "tool_use", "id": tool_id, "name": "Agent", "input": {"description": "Read the files", "prompt": "read", "subagent_type": "general-purpose"}}])
    out({"type": "system", "subtype": "task_started", "task_id": "task1", "tool_use_id": tool_id, "description": "Read the files", "subagent_type": "general-purpose", "task_type": "local_agent", "session_id": SESSION})
    assistant([{"type": "tool_use", "id": "toolu_child", "name": "Read", "input": {"file_path": "/x/a.txt"}}], parent=tool_id)
    out({"type": "system", "subtype": "task_progress", "task_id": "task1", "tool_use_id": tool_id, "description": "Reading a.txt", "subagent_type": "general-purpose",
         "usage": {"total_tokens": 15026, "tool_uses": 1, "duration_ms": 1418}, "last_tool_name": "Read", "session_id": SESSION})
    out({"type": "system", "subtype": "task_progress", "task_id": "task1", "tool_use_id": tool_id, "description": "Reading b.txt", "subagent_type": "general-purpose",
         "usage": {"total_tokens": 16100, "tool_uses": 2, "duration_ms": 2418}, "last_tool_name": "Read", "session_id": SESSION})
    out({"type": "system", "subtype": "task_notification", "task_id": "task1", "tool_use_id": tool_id, "status": "completed", "summary": "Read the files", "output_file": "", "session_id": SESSION})
    tool_result(tool_id, "They hold alpha and beta.")
    finish("msg_agent_done", "The files hold alpha and beta.")


def question_scenario():
    tool_input = {"questions": [
        {"question": "Which library?", "header": "Library", "multiSelect": False, "options": [{"label": "serde", "description": "Fast"}, {"label": "miniserde", "description": "Small"}]},
        {"question": "Which extras?", "header": "Extras", "multiSelect": True, "options": [{"label": "logging", "description": "Log it"}, {"label": "tests", "description": "Test it"}]},
    ]}

    def then(tool_id, response):
        body = response.get("response", {})
        if body.get("behavior") == "allow":
            answers = body.get("updatedInput", {}).get("answers", {})
            tool_result(tool_id, "User has answered: " + json.dumps(answers, sort_keys=True))
            finish("msg_q_done", "Answers: " + json.dumps(answers, sort_keys=True))
        else:
            tool_result(tool_id, "The user closed the questions.", True)
            finish("msg_q_closed", "No answers.")

    ask("AskUserQuestion", tool_input, then)


def plan_scenario():
    def then(tool_id, response):
        body = response.get("response", {})
        if body.get("behavior") == "allow":
            plan = body.get("updatedInput", {}).get("plan", "")
            tool_result(tool_id, "Plan approved.")
            finish("msg_plan_done", "Plan: " + plan)
        else:
            tool_result(tool_id, "The user doesn't want the plan.", True)
            finish("msg_plan_refused", "No plan.")

    ask("ExitPlanMode", {"plan": "1. Read\n2. Write"}, then)


def user_message(content):
    global slow
    # The words are the last text block: the editor's context and pictures come before them.
    text = content if isinstance(content, str) else [p.get("text", "") for p in content if p.get("type") == "text"][-1]
    word, _, rest = text.partition(" ")
    out({"type": "system", "subtype": "init", "session_id": SESSION, "model": MODEL, "permissionMode": mode, "cwd": os.getcwd(), "tools": [],
         "mcp_servers": [{"name": m["name"], "status": m["status"], "source": m["scope"]} for m in MCP],
         "slash_commands": ["compact", "context", "review", "config", "my-skill"], "terminal_slash_commands": ["config"], "skills": ["my-skill"]})
    if SIGNED_OUT:
        # As the real program does when it has no login: the reply is the one line, as an error.
        assistant([{"type": "text", "text": "Not logged in \u00b7 Please run /login"}])
        out({"type": "result", "subtype": "success", "is_error": True, "result": "Not logged in \u00b7 Please run /login", "session_id": SESSION,
             "total_cost_usd": 0, "usage": {"input_tokens": 0, "output_tokens": 0}, "terminal_reason": "completed"})
        return
    if word == "hello":
        stream_text("msg_hello", ["Hel", "lo ", "there"])
        result()
    elif word in ("edit", "write"):
        edit_scenario(rest.strip(), word)
    elif word == "question":
        question_scenario()
    elif word == "plan":
        plan_scenario()
    elif word == "bash":
        bash_scenario()
    elif word == "run":
        bash_scenario(rest.strip())
    elif text.startswith("You are the planner"):
        for title in ("Plan step one", "Plan step two"):
            mcp_call("add_task", {"title": title, "details": "from the planner"})
        finish("msg_planned", "Planned.")
    elif word == "board":
        name, _, payload = rest.partition(" ")
        finish("msg_board", mcp_call(name, json.loads(payload or "{}")))
    elif word == "agent":
        agent_scenario()
    elif word == "slow":
        slow = True
        stream_text("msg_slow", ["Working on it"])
    elif word == "garbage":
        out("this is not json at all")
        out('{"type":"assistant","message":{"id":"x","content":[')
        stream_text("msg_garbage", ["Still here"])
        result()
    elif word == "title":
        out({"type": "system", "subtype": "session_title_changed", "title": "Tidy the parser", "session_id": SESSION})
        finish("msg_title", "Titled.")
    elif word == "limit":
        out({"type": "rate_limit_event", "rate_limit_info": {"status": "allowed", "unifiedWindows": {"five_hour": {"utilization": 0.5, "resetsAt": 1900000000, "status": "allowed"}}}, "session_id": SESSION})
        finish("msg_limit", "Limited.")
    elif word == "die":
        sys.stderr.write("something went badly wrong\n")
        sys.exit(3)
    else:
        finish("msg_echo", "You said: " + text)


def control(message):
    global slow, mode
    request_id = message["request_id"]
    request = message["request"]
    kind = request["subtype"]
    if kind == "initialize":
        account = {} if SIGNED_OUT else {"email": "ann@example.com", "subscriptionType": "max", "tokenSource": "claude.ai", "apiProvider": "firstParty"}
        reply(request_id, {"models": models(), "current_permission_mode": mode, "account": account, "commands": [
            {"name": "compact", "description": "Clear history but keep a summary", "argumentHint": "<optional instructions>"},
            {"name": "context", "description": "Show what fills the context", "argumentHint": ""},
            {"name": "review", "description": "Review a pull request", "argumentHint": "[pr]", "aliases": ["pr-review"]},
            {"name": "config", "description": "Open the settings", "argumentHint": ""},
            {"name": "my-skill", "description": "A skill of the project's", "argumentHint": ""},
            {"name": "__internal", "description": "Not for people", "argumentHint": ""}]})
    elif kind == "mcp_status":
        # A sign-in that the "browser" finishes by itself connects the server by the time it's next asked about.
        if AUTH["waiting"] and "--auth-auto" in ARGS:
            for server in MCP:
                if server["name"] == AUTH["waiting"]:
                    server["status"] = "connected"
            AUTH["waiting"] = None
        reply(request_id, {"mcpServers": MCP + added_servers()})
    elif kind == "mcp_authenticate":
        found = [m for m in MCP if m["name"] == request.get("serverName")]
        if not found:
            reply(request_id, error="Server not found: " + str(request.get("serverName")))
        elif found[0]["status"] != "needs-auth":
            reply(request_id, {"requiresUserAction": False, "callbackExpected": False})
        else:
            AUTH["waiting"] = found[0]["name"]
            reply(request_id, {"authUrl": "https://auth.example/authorize?server=" + found[0]["name"] + "&state=abc", "requiresUserAction": True,
                               "callbackExpected": True, "redirectScheme": "localhost", "state": "abc", "callbackPort": 5555})
    elif kind == "mcp_oauth_callback_url":
        if not AUTH["waiting"]:
            reply(request_id, error='No OAuth flow in progress for "%s" \u2014 call mcp_authenticate first' % request.get("serverName"))
        elif "code=" not in request.get("callbackUrl", ""):
            reply(request_id, error="Invalid callback URL \u2014 no authorization code, or it belongs to a different sign-in attempt (state mismatch).")
        else:
            for server in MCP:
                if server["name"] == AUTH["waiting"]:
                    server["status"] = "connected"
            AUTH["waiting"] = None
            reply(request_id, {})
    elif kind in ("mcp_toggle", "mcp_reconnect"):
        found = [m for m in MCP if m["name"] == request.get("serverName")]
        if not found:
            reply(request_id, error="No MCP server found with name: " + str(request.get("serverName")))
        else:
            server = found[0]
            if kind == "mcp_reconnect":
                server["status"] = "connected"
                server.pop("error", None)
            elif request.get("enabled"):
                server["status"] = "needs-auth" if server["name"] == "crm" else "connected"
            else:
                server["status"] = "disabled"
            reply(request_id, {})
    elif kind == "get_context_usage":
        reply(request_id, {"categories": [], "totalTokens": 250000, "maxTokens": 1000000, "percentage": 25})
    elif kind == "get_usage":
        if "--no-limits" in ARGS:
            reply(request_id, {"rate_limits_available": False, "rate_limits": None})
        else:
            reply(request_id, {"rate_limits_available": True, "rate_limits": {
                "five_hour": {"utilization": 42, "resets_at": "2030-01-01T10:00:00+00:00"},
                "seven_day": {"utilization": 19, "resets_at": "2030-01-05T10:00:00+00:00"}, "seven_day_opus": None}})
    elif kind == "set_model":
        reply(request_id, {"model": "fake-" + str(request.get("model") or "default")})
    elif kind == "set_permission_mode":
        if request["mode"] == "bypassPermissions" and "--no-bypass" in ARGS:
            reply(request_id, error="Cannot set permission mode to bypassPermissions")
        else:
            mode = request["mode"]
            reply(request_id, {"mode": mode})
    elif kind == "interrupt":
        reply(request_id, {"still_queued": []})
        if slow:
            slow = False
            tool_result_note = {"type": "user", "message": {"role": "user", "content": [{"type": "text", "text": "[Request interrupted by user]"}]}}
            out(tool_result_note)
            result("error_during_execution", True, "")
    elif kind in ("apply_flag_settings", "stop_task"):
        reply(request_id, {})
    else:
        reply(request_id, error="unknown request " + kind)


def auth():
    """`claude auth status|login|logout`, as the real ones answer (the login would open a browser, so it only says so)."""
    word = ARGS[ARGS.index("auth") + 1]
    if LOG:
        with open(LOG, "a") as log:
            log.write(json.dumps({"auth": ARGS[ARGS.index("auth"):]}) + "\n")
    if word == "status":
        print(json.dumps({"loggedIn": not SIGNED_OUT, "authMethod": "claude.ai", "email": "ann@example.com", "subscriptionType": "max"}))
    elif word == "login":
        print("Opening browser to sign in\u2026")
    elif word == "logout":
        print("Successfully logged out from your Anthropic account.")


def calls_file():
    """Where `mcp add` and `mcp remove` are kept: the file named by --log, or one in the folder it was run in."""
    return LOG or os.path.join(os.getcwd(), "fake-claude-calls.log")


def added_servers():
    """The servers `claude mcp add` was told to make, as the folder it ran in keeps them."""
    path = os.path.join(os.getcwd(), ".fake-mcp-added")
    if not os.path.exists(path):
        return []
    return [{"name": line.split()[0], "status": "connected", "scope": line.split()[1]} for line in open(path).read().splitlines() if line.strip()]


def mcp_command():
    """`claude mcp add|remove`, which keep what they were run with and the account folder they ran on."""
    words = ARGS[ARGS.index("mcp") + 1:]
    with open(calls_file(), "a") as log:
        log.write(json.dumps({"mcp": words, "config_dir": os.environ.get("CLAUDE_CONFIG_DIR"), "cwd": os.getcwd()}) + "\n")
    if "--refuse" in ARGS:
        sys.stderr.write("error: the server already exists\n")
        sys.exit(1)
    scope = words[words.index("--scope") + 1] if "--scope" in words else "local"
    kept = os.path.join(os.getcwd(), ".fake-mcp-added")
    lines = open(kept).read().splitlines() if os.path.exists(kept) else []
    if words[0] == "add":
        name = [w for i, w in enumerate(words[1:], 1) if not w.startswith("-") and words[i - 1] not in ("--scope", "--transport", "-e", "--header")][0]
        lines.append(name + " " + scope)
        print("Added MCP server " + name)
    else:
        name = words[-1]
        lines = [l for l in lines if l.split()[0] != name]
        print("Removed MCP server " + name)
    with open(kept, "w") as handle:
        handle.write("\n".join(lines) + "\n")


def main():
    if "auth" in ARGS:
        auth()
        return
    if "mcp" in ARGS:
        mcp_command()
        return
    if LOG:
        with open(LOG, "a") as log:
            log.write(json.dumps({"argv": ARGS, "config_dir": os.environ.get("CLAUDE_CONFIG_DIR"), "mine": os.environ.get("LIM_TEST_TOKEN")}) + "\n")
    for line in sys.stdin:
        if LOG:
            with open(LOG, "a") as log:
                log.write(line.rstrip("\n") + "\n")
        try:
            message = json.loads(line)
        except ValueError:
            continue
        kind = message.get("type")
        if kind == "control_request":
            control(message)
        elif kind == "control_response":
            handler = pending.pop(message["response"]["request_id"], None)
            if handler:
                handler(message["response"])
        elif kind == "user":
            user_message(message["message"]["content"])


main()
