#!/usr/bin/env python3
"""Query the live, patch-exact LCU REST & WebSocket API specification via HexLoom CDP.

Unlike `/swagger/v3/openapi.json` (which returns 404 on CN and many recent builds),
`POST /help?format=Console` and `POST /help?target=<Name>&format=Console` are built
into every League Client backend and return the exact HTTP methods, URL templates,
parameter types, nested request/response struct schemas, enums, and WAMP events for
the currently running client.

Usage:
  dump_lcu_help.py [--port 9222] --search <keyword>
  dump_lcu_help.py [--port 9222] --describe <FunctionName | /url/path | EventName | TypeName> [--raw]
  dump_lcu_help.py [--port 9222] [<out.md | out.json>]
"""
import argparse
import json
import sys
import urllib.parse
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from cdp import CDPClient, get_main_page_ws


def fetch_help(cdp: CDPClient, query: str) -> dict:
    url = f"/help?{query}" if query else "/help"
    expr = (
        f"fetch({json.dumps(url)}, {{ method: 'POST' }})"
        ".then(async r => ({ ok: r.ok, status: r.status, text: await r.text() }))"
    )
    res = cdp.call(
        "Runtime.evaluate",
        {"expression": expr, "awaitPromise": True, "returnByValue": True},
    )
    if "exceptionDetails" in res:
        raise RuntimeError(f"CDP evaluate error: {res['exceptionDetails']}")
    payload = res.get("result", {}).get("value")
    if not isinstance(payload, dict) or not payload.get("ok") or payload.get("status") != 200:
        status = payload.get("status") if isinstance(payload, dict) else "unknown"
        text = payload.get("text", "") if isinstance(payload, dict) else ""
        raise RuntimeError(f"POST {url} failed (HTTP {status}): {text[:240]}")
    raw = payload.get("text")
    if not raw:
        raise RuntimeError(f"Empty response from POST {url}")
    return json.loads(raw)


def format_type(spec, indent: int = 0, depth: int = 0) -> list[str]:
    """Render a `format=Console` type spec (primitive, struct, or enum) concisely."""
    pad = "  " * indent
    if isinstance(spec, str):
        return [f"`{spec}`"]
    if not isinstance(spec, dict) or not spec:
        return ["`object`"]
    if depth >= 4:
        names = ", ".join(spec.keys())
        return [f"`{names}` (nested; run `--describe {names}` for details)"]

    lines: list[str] = []
    for type_name, body in spec.items():
        if not isinstance(body, dict):
            lines.append(f"`{type_name}`")
            continue
        desc = body.get("description") or ""
        desc_sfx = f" — {desc}" if desc else ""
        if "values" in body and isinstance(body["values"], list):
            vals = ", ".join(
                f"`{v.get('name')}` ({v.get('value')})"
                for v in body["values"]
                if isinstance(v, dict)
            )
            lines.append(f"enum `{type_name}`{desc_sfx}: {vals}")
        elif "fields" in body and isinstance(body["fields"], list):
            lines.append(f"struct `{type_name}`{desc_sfx}:")
            for field_entry in body["fields"]:
                if not isinstance(field_entry, dict):
                    continue
                for fname, finfo in field_entry.items():
                    if not isinstance(finfo, dict):
                        continue
                    opt = "?" if finfo.get("optional") else ""
                    fdesc = finfo.get("description") or ""
                    fdesc_sfx = f" — {fdesc}" if fdesc else ""
                    sub = format_type(finfo.get("type", "object"), indent + 1, depth + 1)
                    if len(sub) == 1:
                        lines.append(f"{pad}  - `{fname}{opt}`: {sub[0]}{fdesc_sfx}")
                    else:
                        lines.append(f"{pad}  - `{fname}{opt}`: {sub[0]}{fdesc_sfx}")
                        lines.extend(sub[1:])
        else:
            lines.append(f"`{type_name}`{desc_sfx}")
    return lines


def format_described_entry(name: str, info: dict) -> str:
    out: list[str] = []
    method = info.get("http_method")
    url = info.get("url")
    if method and url:
        out.append(f"### `{method} {url}`")
        out.append(f"- Function: `{name}`")
    else:
        out.append(f"### `{name}`")

    desc = info.get("description") or info.get("help") or ""
    if desc:
        out.append(f"- Description: {desc}")

    if "arguments" in info and isinstance(info["arguments"], list):
        args_list = info["arguments"]
        if not args_list:
            out.append("- Arguments: *(none)*")
        else:
            out.append("- Arguments:")
            for arg_entry in args_list:
                if not isinstance(arg_entry, dict):
                    continue
                for aname, ainfo in arg_entry.items():
                    if not isinstance(ainfo, dict):
                        out.append(f"  - `{aname}`: `{ainfo}`")
                        continue
                    opt = "?" if ainfo.get("optional") else ""
                    adesc = ainfo.get("description") or ""
                    adesc_sfx = f" — {adesc}" if adesc else ""
                    sub = format_type(ainfo.get("type", "object"), indent=1, depth=0)
                    out.append(f"  - `{aname}{opt}`: {sub[0]}{adesc_sfx}")
                    out.extend(sub[1:])

    if "returns" in info:
        ret_lines = format_type(info["returns"], indent=0, depth=0)
        out.append(f"- Returns: {ret_lines[0]}")
        out.extend(ret_lines[1:])

    if "fields" in info or "values" in info:
        type_lines = format_type({name: info}, indent=0, depth=0)
        out.extend(type_lines)
    elif "type" in info and not method:
        ev_lines = format_type(info["type"], indent=0, depth=0)
        out.append(f"- Payload: {ev_lines[0]}")
        out.extend(ev_lines[1:])

    return "\n".join(out)


def event_topic_to_uri(topic: str) -> str | None:
    if topic.startswith("OnJsonApiEvent_"):
        return "/" + topic[len("OnJsonApiEvent_"):].replace("_", "/")
    return None


def main():
    parser = argparse.ArgumentParser(
        description="Query live, patch-exact LCU REST & WebSocket API specs via HexLoom CDP."
    )
    parser.add_argument("--port", type=int, default=None, help="CDP port (default: 9222 or HEXLOOM_CDP_PORT)")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--search", metavar="KEYWORD", help="Search live REST routes, events, and types")
    mode.add_argument(
        "--describe",
        metavar="TARGET",
        help="Describe a FunctionName, /url/path, EventName, or TypeName",
    )
    parser.add_argument("--raw", action="store_true", help="Print raw JSON output with --describe")
    parser.add_argument("out", nargs="?", help="Optional output path (.md or .json) for full catalog export")
    ns = parser.parse_args()

    port = ns.port
    search = ns.search.lower() if ns.search is not None else None
    describe = ns.describe
    raw_json = ns.raw
    positional = [ns.out] if ns.out else []

    cdp = CDPClient(get_main_page_ws(port))
    try:
        if describe:
            if describe.startswith("/"):
                data = fetch_help(cdp, "format=Console")
                funcs = data.get("functions", {})
                target_lower = describe.lower().rstrip("/")
                exact = [
                    (k, v)
                    for k, v in sorted(funcs.items())
                    if isinstance(v, dict) and str(v.get("url", "")).lower().rstrip("/") == target_lower
                ]
                hits = exact or [
                    (k, v)
                    for k, v in sorted(funcs.items())
                    if isinstance(v, dict) and target_lower in str(v.get("url", "")).lower()
                ]
                if not hits:
                    print(f"No live LCU REST endpoint matched `{describe}`.", file=sys.stderr)
                    sys.exit(1)
                selected = hits[:10]
                if raw_json:
                    print(json.dumps(dict(selected), indent=2, ensure_ascii=False))
                else:
                    for fn_name, fn_info in selected:
                        print(format_described_entry(fn_name, fn_info))
                        print()
                    if len(hits) > len(selected):
                        print(f"... ({len(hits) - len(selected)} more matching endpoints; refine the URL or pass a specific function name)")
                return

            q = urllib.parse.urlencode({"target": describe, "format": "Console"})
            detail = fetch_help(cdp, q)
            if raw_json:
                print(json.dumps(detail, indent=2, ensure_ascii=False))
            else:
                for k, v in detail.items():
                    if isinstance(v, dict):
                        print(format_described_entry(k, v))
                        print()
            return

        data = fetch_help(cdp, "format=Console")
        events = data.get("events", {}) if isinstance(data.get("events"), dict) else {}
        functions = data.get("functions", {}) if isinstance(data.get("functions"), dict) else {}
        types = data.get("types", {}) if isinstance(data.get("types"), dict) else {}

        if search:
            rest_hits = []
            for k, v in sorted(functions.items()):
                if not isinstance(v, dict):
                    continue
                url = str(v.get("url", ""))
                method = str(v.get("http_method", ""))
                desc = str(v.get("description", ""))
                haystack = f"{method} {url} {k} {desc}".lower()
                if search in haystack:
                    rest_hits.append((method or "CALL", url or k, k, desc))

            ev_hits = []
            for k, v in sorted(events.items()):
                uri = event_topic_to_uri(k) or ""
                desc = v.get("description", "") if isinstance(v, dict) else ""
                if search in f"{k} {uri} {desc}".lower():
                    ev_hits.append((k, uri, desc))

            type_hits = [k for k in sorted(types.keys()) if search in k.lower()]

            print(
                f"# Live LCU API Search `{search}`: "
                f"{len(rest_hits)} endpoints, {len(ev_hits)} events, {len(type_hits)} types\n"
            )
            if rest_hits:
                print("## REST Endpoints (run `--describe <FunctionName>` or `--describe <url>` for full schema)")
                for method, url, fn_name, desc in rest_hits[:60]:
                    desc_sfx = f" — {desc}" if desc else ""
                    print(f"- `{method:6} {url}`  (`{fn_name}`){desc_sfx}")
                if len(rest_hits) > 60:
                    print(f"- ... ({len(rest_hits) - 60} more endpoints)")
            if ev_hits:
                print("\n## WebSocket Events (`onEvent(...)`)")
                for topic, uri, desc in ev_hits[:40]:
                    uri_hint = f" -> `onEvent('{uri}', cb)`" if uri else ""
                    desc_sfx = f" — {desc}" if desc else ""
                    print(f"- `{topic}`{uri_hint}{desc_sfx}")
                if len(ev_hits) > 40:
                    print(f"- ... ({len(ev_hits) - 40} more events)")
            if type_hits:
                print("\n## Types (run `--describe <TypeName>` for fields/enum values)")
                for tname in type_hits[:30]:
                    print(f"- `{tname}`")
                if len(type_hits) > 30:
                    print(f"- ... ({len(type_hits) - 30} more types)")
            return

        out_path = Path(positional[0]) if positional else None
        if out_path and out_path.suffix.lower() == ".json":
            out_path.write_text(json.dumps(data, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
            print(
                f"Exported full live LCU Console spec "
                f"({len(functions)} functions, {len(events)} events, {len(types)} types) -> {out_path}"
            )
            return

        lines = [
            "# Live LCU API Catalog (`POST /help?format=Console`)",
            "",
            f"- REST Functions: **{len(functions)}**",
            f"- WebSocket Events: **{len(events)}**",
            f"- Types: **{len(types)}**",
            "",
            "Run `python3 scripts/dump_lcu_help.py --describe <FunctionName|/url|TypeName>` to inspect full parameter and response schemas.",
            "",
            "## REST Endpoints",
            "",
        ]
        for k, v in sorted(functions.items()):
            if isinstance(v, dict) and v.get("url"):
                method = v.get("http_method", "CALL")
                lines.append(f"- `{method:6} {v['url']}`  (`{k}`)")
            else:
                lines.append(f"- `{k}`")

        lines.append("\n## WebSocket Events\n")
        for k in sorted(events.keys()):
            uri = event_topic_to_uri(k)
            lines.append(f"- `{k}`" + (f" (`{uri}`)" if uri else ""))

        output = "\n".join(lines) + "\n"
        if out_path:
            out_path.write_text(output, encoding="utf-8")
            print(f"Exported {len(functions)} endpoints + {len(events)} events -> {out_path}")
        else:
            print(output[:4000])
            print(
                f"\n... (use `--search <kw>`, `--describe <name|/url>`, or pass an output .md/.json path)"
            )
    finally:
        cdp.close()


if __name__ == "__main__":
    main()
