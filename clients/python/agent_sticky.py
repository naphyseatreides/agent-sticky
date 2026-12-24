"""Zero-dependency Python SDK for AgentSticky (Windows 11 Desktop & Cloud VM Relay).

Usage:
    from agent_sticky import StickyClient

    client = StickyClient(agent="vm-research-agent")  # reads STICKY_URL & STICKY_TOKEN
    client.send_json({"processed": 128, "ok": True}, title="Rutin Tarama")
    client.send_file("/tmp/chart.png", title="Saatlik Grafik")
    client.send_file("/tmp/summary.pdf", title="Özet PDF", priority="high")
"""

from __future__ import annotations

import argparse
import base64
import json
import mimetypes
import os
import sys
import urllib.error
import urllib.request
from pathlib import Path
from typing import Any, Dict, Optional, Union

DEFAULT_URL = "http://127.0.0.1:17420"


def _infer_mime_and_type(path: Path) -> tuple[str, str]:
    ext = path.suffix.lower()
    if ext == ".pdf":
        return "application/pdf", "pdf"
    if ext in {".png", ".jpg", ".jpeg", ".webp", ".gif", ".svg"}:
        mime = mimetypes.guess_type(path.name)[0] or f"image/{ext.lstrip('.')}"
        if ext == ".svg":
            mime = "image/svg+xml"
        return mime, "image"
    if ext == ".json":
        return "application/json", "json"
    if ext in {".md", ".markdown"}:
        return "text/markdown", "markdown"
    mime = mimetypes.guess_type(path.name)[0] or "application/octet-stream"
    return mime, "text"


class StickyClient:
    """HTTP client that pushes agent outputs directly to AgentSticky."""

    def __init__(
        self,
        url: Optional[str] = None,
        token: Optional[str] = None,
        agent: str = "python-agent",
        timeout: float = 15.0,
    ) -> None:
        self.url = (url or os.environ.get("STICKY_URL") or DEFAULT_URL).rstrip("/")
        self.token = token if token is not None else os.environ.get("STICKY_TOKEN")
        self.agent = agent
        self.timeout = timeout

    def _post_json(self, payload: Dict[str, Any]) -> Dict[str, Any]:
        data = json.dumps(payload).encode("utf-8")
        headers = {
            "Content-Type": "application/json",
            "Accept": "application/json",
        }
        if self.token:
            headers["Authorization"] = f"Bearer {self.token}"

        req = urllib.request.Request(
            f"{self.url}/api/v1/notes",
            data=data,
            headers=headers,
            method="POST",
        )
        try:
            with urllib.request.urlopen(req, timeout=self.timeout) as resp:
                raw = resp.read().decode("utf-8")
                return json.loads(raw) if raw else {"status": resp.status}
        except urllib.error.HTTPError as exc:
            detail = exc.read().decode("utf-8", errors="replace")
            raise RuntimeError(f"AgentSticky HTTP {exc.code}: {detail}") from exc

    def send_text(
        self,
        text: str,
        title: str = "Agent Note",
        priority: str = "normal",
        color: Optional[str] = None,
        pinned: bool = True,
        markdown: bool = False,
    ) -> Dict[str, Any]:
        payload: Dict[str, Any] = {
            "agent": self.agent,
            "title": title,
            "content_type": "markdown" if markdown else "text",
            "priority": priority,
            "pinned": pinned,
            "body": text,
        }
        if color:
            payload["color"] = color
        return self._post_json(payload)

    def send_json(
        self,
        data: Union[Dict[str, Any], list, str],
        title: str = "Parsed JSON",
        priority: str = "normal",
        color: Optional[str] = None,
        pinned: bool = True,
    ) -> Dict[str, Any]:
        if isinstance(data, str):
            parsed = json.loads(data)
            formatted = json.dumps(parsed, ensure_ascii=False, indent=2)
        else:
            formatted = json.dumps(data, ensure_ascii=False, indent=2)

        payload: Dict[str, Any] = {
            "agent": self.agent,
            "title": title,
            "content_type": "json",
            "priority": priority,
            "pinned": pinned,
            "body": formatted,
        }
        if color:
            payload["color"] = color
        return self._post_json(payload)

    def send_file(
        self,
        file_path: Union[str, os.PathLike[str]],
        title: Optional[str] = None,
        priority: str = "normal",
        color: Optional[str] = None,
        pinned: bool = True,
        body: Optional[str] = None,
    ) -> Dict[str, Any]:
        path = Path(file_path)
        raw_bytes = path.read_bytes()
        mime_type, content_type = _infer_mime_and_type(path)

        resolved_body = body
        if resolved_body is None and content_type in {"json", "markdown", "text"}:
            text = raw_bytes.decode("utf-8", errors="replace")
            if content_type == "json":
                try:
                    resolved_body = json.dumps(json.loads(text), ensure_ascii=False, indent=2)
                except json.JSONDecodeError:
                    resolved_body = text
            else:
                resolved_body = text

        payload: Dict[str, Any] = {
            "agent": self.agent,
            "title": title or path.name,
            "content_type": content_type,
            "priority": priority,
            "pinned": pinned,
            "body": resolved_body,
            "attachment": {
                "filename": path.name,
                "mime_type": mime_type,
                "size_bytes": len(raw_bytes),
                "data_base64": base64.b64encode(raw_bytes).decode("ascii"),
            },
        }
        if color:
            payload["color"] = color
        return self._post_json(payload)


def _main(argv: Optional[list[str]] = None) -> int:
    parser = argparse.ArgumentParser(description="Send agent outputs to AgentSticky")
    parser.add_argument("--url", default=None, help="Relay or local AgentSticky URL")
    parser.add_argument("--token", default=None, help="Bearer token")
    parser.add_argument("--agent", default="python-agent", help="Agent name")
    parser.add_argument("--title", default=None, help="Sticky note title")
    parser.add_argument("--priority", default="normal", choices=["low", "normal", "high", "urgent"])
    parser.add_argument("--color", default=None, choices=["yellow", "mint", "sky", "violet", "coral", "slate"])
    parser.add_argument("--unpinned", action="store_true")
    parser.add_argument("--json", action="store_true")
    parser.add_argument("--markdown", action="store_true")
    parser.add_argument("--file", default=None)
    parser.add_argument("--body", default=None)
    args = parser.parse_args(argv)

    client = StickyClient(url=args.url, token=args.token, agent=args.agent)
    pinned = not args.unpinned

    if args.file:
        result = client.send_file(
            args.file,
            title=args.title,
            priority=args.priority,
            color=args.color,
            pinned=pinned,
            body=args.body,
        )
    else:
        text = args.body if args.body is not None else sys.stdin.read()
        if args.json:
            result = client.send_json(
                text,
                title=args.title or "Parsed JSON",
                priority=args.priority,
                color=args.color,
                pinned=pinned,
            )
        else:
            result = client.send_text(
                text,
                title=args.title or "Agent Note",
                priority=args.priority,
                color=args.color,
                pinned=pinned,
                markdown=args.markdown,
            )

    print(json.dumps(result, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    raise SystemExit(_main())
