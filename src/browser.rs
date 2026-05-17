//! browser.rs — Web browsing, search, and RSS capabilities
//!
//! Tools available to agents via XML tags:
//!   <web_fetch url="https://..."/>
//!   <web_search query="..." engine="google|ddg"/>
//!   <rss_fetch url="https://..."/>
//!   <playwright_run script="js code"/>

use anyhow::{Context, Result};
use reqwest::Client;
use std::time::Duration;

// ── Client ───────────────────────────────────────────────────────────────────

fn client() -> Client {
    Client::builder()
        .timeout(Duration::from_secs(30))
        .user_agent("Mozilla/5.0 (compatible; rorocode/0.1; +https://github.com/rorocode)")
        .build()
        .unwrap_or_default()
}

// ── Operations ───────────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub enum BrowserOp {
    Fetch   { url: String },
    Search  { query: String, engine: String },
    Rss     { url: String },
    Playwright { script: String },
}

impl BrowserOp {
    pub fn description(&self) -> String {
        match self {
            BrowserOp::Fetch   { url }         => format!("Fetch URL: {}", url),
            BrowserOp::Search  { query, engine }=> format!("Search ({}) for: {}", engine, query),
            BrowserOp::Rss     { url }          => format!("Read RSS: {}", url),
            BrowserOp::Playwright { script }    => format!("Playwright: {}…", &script[..script.len().min(60)]),
        }
    }
}

// ── Executor ─────────────────────────────────────────────────────────────────

pub async fn execute(op: &BrowserOp) -> Result<String> {
    match op {
        BrowserOp::Fetch { url }          => fetch_url(url).await,
        BrowserOp::Search { query, engine }=> search(query, engine).await,
        BrowserOp::Rss    { url }          => fetch_rss(url).await,
        BrowserOp::Playwright { script }   => run_playwright(script).await,
    }
}

// ── Fetch URL ─────────────────────────────────────────────────────────────────

async fn fetch_url(url: &str) -> Result<String> {
    let resp = client()
        .get(url)
        .send()
        .await
        .with_context(|| format!("Failed to fetch {}", url))?;

    let status = resp.status();
    if !status.is_success() {
        anyhow::bail!("HTTP {} from {}", status, url);
    }

    let html = resp.text().await?;
    Ok(html_to_text(&html, url))
}

/// Strip HTML tags and return readable plain text (max ~4000 chars)
fn html_to_text(html: &str, url: &str) -> String {
    let mut out   = String::with_capacity(4096);
    let mut in_tag  = false;
    let mut in_script = false;
    let mut in_style  = false;
    let mut buf   = String::new();

    out.push_str(&format!("[Source: {}]\n\n", url));

    let bytes = html.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i] as char;
        match c {
            '<' => {
                // Flush text buffer
                let trimmed = buf.trim().to_string();
                if !trimmed.is_empty() && !in_script && !in_style {
                    out.push_str(&trimmed);
                    out.push(' ');
                }
                buf.clear();
                in_tag = true;

                // Detect script/style
                let rest = &html[i..];
                if rest.to_lowercase().starts_with("<script") { in_script = true; }
                if rest.to_lowercase().starts_with("</script") { in_script = false; }
                if rest.to_lowercase().starts_with("<style")  { in_style  = true; }
                if rest.to_lowercase().starts_with("</style") { in_style  = false; }

                // Block-level tags → newline
                for tag in &["<p","<br","<div","<h1","<h2","<h3","<h4","<li","<tr"] {
                    if rest.to_lowercase().starts_with(tag) {
                        out.push('\n');
                        break;
                    }
                }
            }
            '>' => { in_tag = false; }
            _ if in_tag => {}
            _ => { buf.push(c); }
        }
        i += 1;
    }

    // Decode common HTML entities
    let out = out
        .replace("&amp;",  "&")
        .replace("&lt;",   "<")
        .replace("&gt;",   ">")
        .replace("&quot;", "\"")
        .replace("&nbsp;", " ")
        .replace("&#39;",  "'");

    // Collapse whitespace and trim
    let lines: Vec<&str> = out.lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .collect();
    let result = lines.join("\n");

    // Cap at ~5000 chars
    if result.len() > 5000 {
        format!("{}\n\n[... truncated, {} chars total]", &result[..5000], result.len())
    } else {
        result
    }
}

// ── Web Search ───────────────────────────────────────────────────────────────

async fn search(query: &str, engine: &str) -> Result<String> {
    let url = match engine.to_lowercase().as_str() {
        "google" => format!(
            "https://www.google.com/search?q={}&num=10",
            urlencoding(query)
        ),
        _ => format!(
            "https://html.duckduckgo.com/html/?q={}",
            urlencoding(query)
        ),
    };

    let html = client()
        .get(&url)
        .header("Accept-Language", "en-US,en;q=0.9")
        .send()
        .await
        .with_context(|| format!("Search failed for: {}", query))?
        .text()
        .await?;

    // Extract search result snippets
    let results = extract_search_results(&html, engine);
    if results.is_empty() {
        Ok(format!("No results found for: {}\n\nRaw (first 2000 chars):\n{}", query, &html[..html.len().min(2000)]))
    } else {
        Ok(format!("Search results for \"{}\"\n\n{}", query, results))
    }
}

fn extract_search_results(html: &str, engine: &str) -> String {
    let mut results = Vec::new();
    let lower = html.to_lowercase();

    if engine.to_lowercase() == "google" {
        // Google: look for <h3> tags (result titles)
        let mut search = html;
        while let Some(h3) = search.find("<h3") {
            let after = &search[h3..];
            if let Some(end) = after.find("</h3>") {
                let tag_content = &after[..end + 5];
                let text = strip_tags(tag_content);
                if !text.trim().is_empty() && text.len() > 10 {
                    results.push(format!("• {}", text.trim()));
                }
            }
            search = &search[h3 + 4..];
            if results.len() >= 10 { break; }
        }
    } else {
        // DuckDuckGo HTML: result titles are in .result__title
        let mut search = html;
        let marker = "result__snippet";
        while let Some(pos) = search.find(marker) {
            let after = &search[pos..];
            if let Some(start) = after.find('>') {
                let content = &after[start+1..];
                if let Some(end) = content.find('<') {
                    let text = content[..end].trim();
                    if !text.is_empty() {
                        results.push(format!("• {}", text));
                    }
                }
            }
            search = &search[pos + marker.len()..];
            if results.len() >= 10 { break; }
        }
    }

    results.join("\n")
}

fn strip_tags(s: &str) -> String {
    let mut out     = String::new();
    let mut in_tag  = false;
    for c in s.chars() {
        match c {
            '<' => { in_tag = true; }
            '>' => { in_tag = false; }
            _ if !in_tag => { out.push(c); }
            _ => {}
        }
    }
    out.replace("&amp;","&").replace("&lt;","<").replace("&gt;",">").replace("&nbsp;"," ")
}

fn urlencoding(s: &str) -> String {
    s.chars().map(|c| match c {
        'A'..='Z' | 'a'..='z' | '0'..='9' | '-' | '_' | '.' | '~' => c.to_string(),
        ' ' => "+".to_string(),
        _   => format!("%{:02X}", c as u32),
    }).collect()
}

// ── RSS ───────────────────────────────────────────────────────────────────────

async fn fetch_rss(url: &str) -> Result<String> {
    let xml = client()
        .get(url)
        .send()
        .await
        .with_context(|| format!("RSS fetch failed: {}", url))?
        .text()
        .await?;

    parse_rss(&xml, url)
}

fn parse_rss(xml: &str, url: &str) -> Result<String> {
    let mut items: Vec<String> = Vec::new();
    let mut rest = xml;

    // Extract <title> and <description> / <summary> from each <item> or <entry>
    for item_tag in &["<item", "<entry"] {
        let mut search = rest;
        let close_tag = if *item_tag == "<item" { "</item>" } else { "</entry>" };

        while let Some(start) = search.find(item_tag) {
            let after = &search[start..];
            let end   = after.find(close_tag).unwrap_or(after.len());
            let block = &after[..end];

            let title = extract_xml_tag(block, "title").unwrap_or_default();
            let desc  = extract_xml_tag(block, "description")
                .or_else(|| extract_xml_tag(block, "summary"))
                .unwrap_or_default();
            let link  = extract_xml_tag(block, "link")
                .or_else(|| extract_xml_attr(block, "link", "href"))
                .unwrap_or_default();

            if !title.is_empty() {
                let short_desc: String = strip_tags(&desc).chars().take(150).collect();
                items.push(format!("▸ {}\n  {}\n  {}", title.trim(), short_desc.trim(), link.trim()));
            }

            search = &search[start + item_tag.len()..];
            if items.len() >= 15 { break; }
        }
    }

    if items.is_empty() {
        Ok(format!("[RSS: {}]\nNo items found or not a valid feed.\nFirst 500 chars:\n{}", url, &xml[..xml.len().min(500)]))
    } else {
        Ok(format!("[RSS: {}]\n\n{}", url, items.join("\n\n")))
    }
}

fn extract_xml_tag(xml: &str, tag: &str) -> Option<String> {
    let open  = format!("<{}", tag);
    let close = format!("</{}>", tag);
    let start = xml.find(&open)?;
    let after = &xml[start..];
    let content_start = after.find('>')? + 1;
    let content = &after[content_start..];
    let end = content.find(&close).unwrap_or(content.find('<').unwrap_or(content.len()));
    let text = content[..end].trim()
        .trim_start_matches("<![CDATA[")
        .trim_end_matches("]]>")
        .trim()
        .to_string();
    if text.is_empty() { None } else { Some(text) }
}

fn extract_xml_attr(xml: &str, tag: &str, attr: &str) -> Option<String> {
    let open = format!("<{}", tag);
    let pos  = xml.find(&open)?;
    let after = &xml[pos..];
    let end   = after.find('>')?;
    let tag_text = &after[..end];
    let attr_search = format!("{}=\"", attr);
    let a = tag_text.find(&attr_search)?;
    let vs = a + attr_search.len();
    let ve = tag_text[vs..].find('"')?;
    Some(tag_text[vs..vs+ve].to_string())
}

// ── Playwright (via Node.js subprocess) ──────────────────────────────────────

async fn run_playwright(script: &str) -> Result<String> {
    // Check if playwright is available
    let check = tokio::process::Command::new("node")
        .arg("--version")
        .output()
        .await;

    if check.is_err() {
        return Ok("Playwright requires Node.js. Install with: npm install -g playwright".to_string());
    }

    // Write temp script
    let tmp = std::env::temp_dir().join("rorocode_playwright.mjs");
    let wrapped = format!(r#"
import {{ chromium }} from 'playwright';
(async () => {{
  const browser = await chromium.launch({{ headless: true }});
  const page    = await browser.newPage();
  let __result  = '';
  const collect = (s) => {{ __result += s + '\n'; }};
  try {{
    {}
  }} catch(e) {{ collect('Error: ' + e.message); }}
  await browser.close();
  process.stdout.write(__result);
}})();
"#, script);

    tokio::fs::write(&tmp, &wrapped).await?;

    let out = tokio::process::Command::new("node")
        .arg(&tmp)
        .output()
        .await
        .context("Failed to run playwright script")?;

    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();

    let _ = tokio::fs::remove_file(&tmp).await;

    if !out.status.success() && stdout.is_empty() {
        anyhow::bail!("Playwright error: {}", stderr.lines().next().unwrap_or("unknown error"));
    }

    Ok(if stdout.is_empty() { format!("(no output)\n{}", stderr) } else { stdout })
}

// ── XML tag parser for orchestrator ──────────────────────────────────────────

pub fn parse_browser_ops(text: &str) -> Vec<BrowserOp> {
    let mut ops = Vec::new();

    // <web_fetch url="..."/>
    let mut rest = text;
    while let Some(s) = rest.find("<web_fetch") {
        let after = &rest[s..];
        let end   = after.find('>').unwrap_or(after.len());
        let tag   = &after[..end];
        if let Some(url) = attr(tag, "url") {
            ops.push(BrowserOp::Fetch { url });
        }
        rest = &after[end.min(after.len()-1)+1..];
        if rest.is_empty() { break; }
    }

    // <web_search query="..." engine="ddg"/>
    let mut rest = text;
    while let Some(s) = rest.find("<web_search") {
        let after = &rest[s..];
        let end   = after.find('>').unwrap_or(after.len());
        let tag   = &after[..end];
        if let Some(query) = attr(tag, "query") {
            let engine = attr(tag, "engine").unwrap_or_else(|| "ddg".to_string());
            ops.push(BrowserOp::Search { query, engine });
        }
        rest = &after[end.min(after.len()-1)+1..];
        if rest.is_empty() { break; }
    }

    // <rss_fetch url="..."/>
    let mut rest = text;
    while let Some(s) = rest.find("<rss_fetch") {
        let after = &rest[s..];
        let end   = after.find('>').unwrap_or(after.len());
        let tag   = &after[..end];
        if let Some(url) = attr(tag, "url") {
            ops.push(BrowserOp::Rss { url });
        }
        rest = &after[end.min(after.len()-1)+1..];
        if rest.is_empty() { break; }
    }

    // <playwright_run>script</playwright_run>
    let mut rest = text;
    while let Some(s) = rest.find("<playwright_run>") {
        let after = &rest[s + "<playwright_run>".len()..];
        if let Some(e) = after.find("</playwright_run>") {
            ops.push(BrowserOp::Playwright { script: after[..e].to_string() });
            rest = &after[e + "</playwright_run>".len()..];
        } else { break; }
    }

    ops
}

fn attr(tag: &str, name: &str) -> Option<String> {
    let search = format!("{}=\"", name);
    let pos    = tag.find(&search)?;
    let after  = &tag[pos + search.len()..];
    let end    = after.find('"')?;
    Some(after[..end].to_string())
}
