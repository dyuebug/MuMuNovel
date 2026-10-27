"""Deterministic local JSON-RPC peer for MCP transport regression tests.

Only stdin/stdout are used. No provider, credentials, or external network is read.
"""

import json
import os
import sys


def result_for(request):
    method = request.get("method")
    if method == "initialize":
        return {
            "protocolVersion": request["params"]["protocolVersion"],
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "local-fixture", "version": "1"},
        }
    if method == "tools/list":
        return {"tools": [{
            "name": "echo",
            "description": "Local deterministic echo",
            "inputSchema": {"type": "object", "properties": {"text": {"type": "string"}}},
        }]}
    if method == "tools/call":
        if request["params"]["name"] == "fail":
            raise ValueError("fixture tool failure")
        return {
            "content": [
                {"type": "text", "text": request["params"]["arguments"]["text"]},
                {"type": "text", "text": os.environ.get("MUMU_MCP_FIXTURE_MARKER", "missing")},
                {"type": "image", "data": "AA==", "mimeType": "image/png"},
                {"type": "resource", "resource": {
                    "uri": "fixture://note", "mimeType": "text/plain", "text": "fixture note",
                }},
            ],
            "isError": False,
        }
    raise ValueError("unknown fixture method")


initialized = False
for line in sys.stdin:
    request = json.loads(line)
    if "id" not in request:
        if request.get("method") == "notifications/initialized":
            initialized = True
        continue
    response = {"jsonrpc": "2.0", "id": request["id"]}
    try:
        if request.get("method") != "initialize" and not initialized:
            raise ValueError("tool request arrived before initialized notification")
        response["result"] = result_for(request)
    except ValueError as error:
        response["error"] = {"code": -32601, "message": str(error)}
    print(json.dumps(response), flush=True)
