"""End-to-end verification script for agent_sticky.py against a live relay or local receiver."""

from __future__ import annotations

import argparse
import base64
import tempfile
from pathlib import Path

from agent_sticky import StickyClient


def make_minimal_pdf() -> bytes:
    return (
        b"%PDF-1.4\n"
        b"1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n"
        b"2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj\n"
        b"3 0 obj << /Type /Page /Parent 2 0 R /MediaBox [0 0 300 200] "
        b"/Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >> endobj\n"
        b"4 0 obj << /Length 44 >> stream\n"
        b"BT /F1 14 Tf 30 100 Td (AgentSticky PDF OK) Tj ET\n"
        b"endstream endobj\n"
        b"5 0 obj << /Type /Font /Subtype /Type1 /BaseFont /Helvetica >> endobj\n"
        b"xref\n0 6\n0000000000 65535 f \n"
        b"0000000009 00000 n \n0000000058 00000 n \n"
        b"0000000115 00000 n \n0000000241 00000 n \n"
        b"0000000334 00000 n \n"
        b"trailer << /Size 6 /Root 1 0 R >>\nstartxref\n404\n%%EOF\n"
    )


def make_minimal_png() -> bytes:
    # Valid 1x1 teal PNG
    return base64.b64decode(
        "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=="
    )


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--url", required=True)
    parser.add_argument("--token", default=None)
    args = parser.parse_args()

    client = StickyClient(url=args.url, token=args.token, agent="python-e2e-agent")

    res_json = client.send_json(
        {"task": "daily-scrape", "rows": 128, "alerts": [{"sku": "A-1", "delta": -12.5}]},
        title="Python SDK JSON",
        priority="high",
    )
    assert res_json.get("content_type") == "json", res_json
    assert res_json.get("id"), res_json

    with tempfile.TemporaryDirectory() as tmp:
        pdf_path = Path(tmp) / "summary.pdf"
        pdf_path.write_bytes(make_minimal_pdf())
        res_pdf = client.send_file(pdf_path, title="Python SDK PDF", priority="urgent")
        assert res_pdf.get("content_type") == "pdf", res_pdf
        assert res_pdf.get("color") == "coral", res_pdf

        png_path = Path(tmp) / "chart.png"
        png_path.write_bytes(make_minimal_png())
        res_img = client.send_file(png_path, title="Python SDK PNG")
        assert res_img.get("content_type") == "image", res_img

    print("PYTHON_E2E_OK", res_json["id"], res_pdf["id"], res_img["id"])
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
