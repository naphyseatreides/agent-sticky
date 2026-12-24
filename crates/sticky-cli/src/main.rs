use std::io::{self, IsTerminal, Read};
use std::path::PathBuf;

use anyhow::{bail, Context, Result};
use clap::Parser;
use reqwest::multipart::{Form, Part};
use sticky_protocol::{infer_mime_type, CreateNoteRequest, NoteContentType, NotePriority};

#[derive(Debug, Parser)]
#[command(
    name = "stickypush",
    about = "Push agent outputs (PDF, parsed JSON, images, Markdown) to AgentSticky Windows 11 desktop notes"
)]
struct Args {
    /// Target AgentSticky local API or Cloud VM sticky-relay base URL
    #[arg(long, env = "STICKY_URL", default_value = "http://127.0.0.1:17420")]
    url: String,

    /// Optional bearer token for authentication
    #[arg(long, env = "STICKY_TOKEN")]
    token: Option<String>,

    /// Source agent identifier (determines sticky color if --color is omitted)
    #[arg(long, env = "STICKY_AGENT", default_value = "cli-agent")]
    agent: String,

    /// Sticky note title
    #[arg(short, long)]
    title: Option<String>,

    /// Priority: low, normal, high, urgent
    #[arg(short, long, default_value = "normal")]
    priority: String,

    /// Optional sticky note color: yellow, mint, sky, violet, coral, slate
    #[arg(short, long)]
    color: Option<String>,

    /// Open sticky note without always-on-top pin
    #[arg(long)]
    unpinned: bool,

    /// Parse and format body/stdin as JSON
    #[arg(long, conflicts_with = "markdown")]
    json: bool,

    /// Render body/stdin as Markdown
    #[arg(long)]
    markdown: bool,

    /// Path to PDF, image, JSON, Markdown, or text file
    #[arg(short, long)]
    file: Option<PathBuf>,

    /// Inline text/JSON body
    #[arg(short, long)]
    body: Option<String>,
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    let endpoint = format!("{}/api/v1/notes", args.url.trim_end_matches('/'));
    let priority = NotePriority::parse_lenient(&args.priority);
    let pinned = !args.unpinned;
    let client = reqwest::Client::new();

    let resp = if let Some(file_path) = &args.file {
        let bytes = std::fs::read(file_path)
            .with_context(|| format!("failed to read file {}", file_path.display()))?;
        let file_name = file_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("attachment.bin")
            .to_string();
        let mime = infer_mime_type(&file_name);
        let title = args.title.clone().unwrap_or_else(|| file_name.clone());

        let mut form = Form::new()
            .text("agent", args.agent.clone())
            .text("title", title)
            .text("priority", args.priority.clone())
            .text("pinned", if pinned { "true" } else { "false" });

        if let Some(color) = &args.color {
            form = form.text("color", color.clone());
        }
        if args.json {
            form = form.text("content_type", "json");
        } else if args.markdown {
            form = form.text("content_type", "markdown");
        }
        if let Some(extra_body) = &args.body {
            form = form.text("body", extra_body.clone());
        }

        let part = Part::bytes(bytes)
            .file_name(file_name)
            .mime_str(mime)
            .context("invalid mime type")?;
        form = form.part("file", part);

        let mut req = client.post(&endpoint).multipart(form);
        if let Some(tok) = &args.token {
            req = req.bearer_auth(tok);
        }
        req.send().await.context("failed to send file to AgentSticky")?
    } else {
        let raw_body = if let Some(b) = args.body.clone() {
            b
        } else if !io::stdin().is_terminal() {
            let mut buf = String::new();
            io::stdin()
                .read_to_string(&mut buf)
                .context("failed to read stdin")?;
            buf
        } else {
            bail!("provide --file, --body, or pipe content via stdin");
        };

        let (formatted_body, content_type) = if args.json {
            let val: serde_json::Value =
                serde_json::from_str(&raw_body).context("stdin/body is not valid JSON")?;
            (serde_json::to_string_pretty(&val)?, Some(NoteContentType::Json))
        } else if args.markdown {
            (raw_body, Some(NoteContentType::Markdown))
        } else {
            let detected = NoteContentType::detect(None, None, Some(&raw_body), false);
            (raw_body, Some(detected))
        };

        let payload = CreateNoteRequest {
            agent: Some(args.agent.clone()),
            title: args.title.clone(),
            content_type,
            priority: Some(priority),
            color: args.color.clone(),
            pinned: Some(pinned),
            body: Some(formatted_body),
            ..Default::default()
        };

        let mut req = client.post(&endpoint).json(&payload);
        if let Some(tok) = &args.token {
            req = req.bearer_auth(tok);
        }
        req.send().await.context("failed to send note to AgentSticky")?
    };

    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        bail!("server rejected note ({status}): {text}");
    }

    println!("{text}");
    Ok(())
}
