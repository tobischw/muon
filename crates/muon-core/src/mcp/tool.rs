//! An MCP server's tool as one of the agent's tools, and its results mapped
//! back: text becomes the result, the first image is shown to the model, and
//! every image is saved with the thread's artifacts so the UI can preview it.

use std::sync::Arc;

use async_trait::async_trait;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use rmcp::model::{CallToolResult, ContentBlock, ResourceContents};
use serde_json::Value;

use super::server::Server;
use super::tool_name;
use crate::assets::MAX_MODEL_IMAGE_BYTES;
use crate::protocol::{ARTIFACT_PREFIX, now_ms};
use crate::tools::{Access, CallView, ModelImage, Tool, ToolContext, ToolOutput, truncate_middle};

/// Most result text sent back to the model, as for the bash tool.
const MAX_OUTPUT_CHARS: usize = 30_000;
/// Most input shown in a permission prompt.
const MAX_DETAIL_CHARS: usize = 2_000;
/// Where MCP images are saved, inside the thread's artifacts.
const IMAGES_DIR: &str = "mcp-images";

pub(super) struct McpTool {
    /// `mcp__<server>__<tool>`.
    name: String,
    /// The tool's own name, which the server knows it by.
    tool: String,
    description: String,
    input_schema: Value,
    read_only: bool,
    server: Arc<Server>,
}

impl McpTool {
    pub fn new(server: Arc<Server>, tool: rmcp::model::Tool) -> Self {
        let server_name = &server.spec.name;
        let description = match tool.description.as_deref() {
            Some(text) if !text.trim().is_empty() => text.to_owned(),
            _ => format!("The {} tool of the {server_name} MCP server.", tool.name),
        };
        Self {
            name: tool_name(server_name, &tool.name),
            read_only: server.spec.read_only_tools.iter().any(|t| *t == tool.name),
            input_schema: Value::Object((*tool.input_schema).clone()),
            tool: tool.name.into_owned(),
            description,
            server,
        }
    }
}

#[async_trait]
impl Tool for McpTool {
    fn name(&self) -> &str {
        &self.name
    }

    fn description(&self) -> &str {
        &self.description
    }

    fn input_schema(&self) -> Value {
        self.input_schema.clone()
    }

    /// Only tools the manifest lists as read-only skip asking; a server's
    /// own `readOnlyHint` isn't trusted.
    fn access(&self, _input: &Value) -> Access {
        if self.read_only {
            Access::Read
        } else {
            Access::Execute
        }
    }

    /// An input field called `command` is the server's business, not a shell
    /// command, so rules match the tool name instead.
    fn command<'a>(&self, _input: &'a Value) -> Option<&'a str> {
        None
    }

    fn view(&self, input: &Value) -> CallView {
        let detail = match input {
            Value::Object(fields) if fields.is_empty() => None,
            Value::Null => None,
            _ => Some(truncate_middle(&input.to_string(), MAX_DETAIL_CHARS)),
        };
        CallView {
            title: format!("{} ({} MCP)", self.tool, self.server.spec.name),
            detail,
        }
    }

    async fn run(&self, input: Value, ctx: &ToolContext) -> ToolOutput {
        let arguments = match input {
            Value::Object(fields) => Some(fields),
            Value::Null => None,
            _ => return ToolOutput::error("The input must be an object."),
        };
        match self.server.call(&self.tool, arguments, &ctx.cancel).await {
            Ok(result) => {
                let label = format!("{}-{}", self.server.spec.name, self.tool);
                to_output(result, &label, ctx).await
            }
            Err(message) => ToolOutput::error(message),
        }
    }
}

/// Map an MCP result onto a tool result. `label` names saved images.
async fn to_output(result: CallToolResult, label: &str, ctx: &ToolContext) -> ToolOutput {
    let mut texts = Vec::new();
    let mut images = Vec::new();
    let mut image_for_model = None;
    for block in result.content {
        match block {
            ContentBlock::Text(text) => texts.push(text.text),
            ContentBlock::Image(image) => {
                let Some(media_type) = model_media_type(&image.mime_type) else {
                    texts.push(format!(
                        "[An image of type {} was left out]",
                        image.mime_type
                    ));
                    continue;
                };
                if let Some(shown) =
                    save_image(&image.data, media_type, label, images.len(), ctx).await
                {
                    images.push(shown);
                }
                let fits = image.data.len() as u64 <= MAX_MODEL_IMAGE_BYTES / 3 * 4;
                if image_for_model.is_none() && fits {
                    image_for_model = Some(ModelImage {
                        media_type,
                        base64: image.data,
                    });
                }
            }
            ContentBlock::Resource(resource) => match resource.resource {
                ResourceContents::TextResourceContents { text, .. } => texts.push(text),
                ResourceContents::BlobResourceContents { uri, .. } => {
                    texts.push(format!("[A binary resource {uri} was left out]"))
                }
                _ => texts.push("[A resource of an unsupported kind was left out]".into()),
            },
            ContentBlock::ResourceLink(link) => texts.push(format!("Resource: {}", link.uri)),
            ContentBlock::Audio(_) => texts.push("[Audio was left out]".into()),
            _ => texts.push("[Content of an unsupported kind was left out]".into()),
        }
    }
    if texts.is_empty()
        && let Some(structured) = &result.structured_content
    {
        texts.push(structured.to_string());
    }
    let text = truncate_middle(texts.join("\n").trim(), MAX_OUTPUT_CHARS);
    let failed = result.is_error == Some(true);
    let summary = summary(&text, images.len(), failed);
    let output = if failed {
        ToolOutput::error(text)
    } else {
        ToolOutput::ok(text, String::new())
    };
    let output = ToolOutput { summary, ..output }.with_images(images);
    match image_for_model {
        Some(image) => output.with_image_for_model(image),
        None => output,
    }
}

fn summary(text: &str, images: usize, failed: bool) -> String {
    let plural = |n: usize, one: &str| format!("{n} {one}{}", if n == 1 { "" } else { "s" });
    match (failed, images) {
        (true, _) => "error".into(),
        (false, 0) if text.is_empty() => "done".into(),
        (false, 0) => plural(text.lines().count(), "line"),
        (false, n) => plural(n, "image"),
    }
}

/// The image types the model can see.
fn model_media_type(mime: &str) -> Option<&'static str> {
    match mime.to_ascii_lowercase().as_str() {
        "image/png" => Some("image/png"),
        "image/jpeg" | "image/jpg" => Some("image/jpeg"),
        "image/gif" => Some("image/gif"),
        "image/webp" => Some("image/webp"),
        _ => None,
    }
}

/// Save an image under the artifacts for the UI; returns how it's shown.
async fn save_image(
    base64: &str,
    media_type: &str,
    label: &str,
    index: usize,
    ctx: &ToolContext,
) -> Option<String> {
    let bytes = STANDARD.decode(base64).ok()?;
    let extension = media_type.strip_prefix("image/")?;
    let file = format!("{IMAGES_DIR}/{label}-{}-{index}.{extension}", now_ms());
    let path = ctx
        .roots
        .resolve_for_write(&format!("{ARTIFACT_PREFIX}{file}"))
        .ok()?;
    tokio::fs::create_dir_all(path.parent()?).await.ok()?;
    tokio::fs::write(&path, bytes).await.ok()?;
    Some(ctx.roots.display(&path))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::mcp::fixture::PIXEL_PNG;

    #[tokio::test]
    async fn text_and_images_map_to_the_result() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = ToolContext::in_dir(dir.path());
        let result = CallToolResult::success(vec![
            ContentBlock::text("first"),
            ContentBlock::image(PIXEL_PNG, "image/png"),
            ContentBlock::text("second"),
            ContentBlock::image("AAAA", "image/tiff"),
        ]);
        let output = to_output(result, "shots-take", &ctx).await;
        assert!(output.ok);
        assert_eq!(
            output.content,
            "first\nsecond\n[An image of type image/tiff was left out]"
        );
        assert_eq!(output.summary, "1 image");
        let image = output.image_for_model.unwrap();
        assert_eq!(
            (image.media_type, image.base64.as_str()),
            ("image/png", PIXEL_PNG)
        );
        assert_eq!(output.images.len(), 1);
        assert!(output.images[0].starts_with("artifact:mcp-images/shots-take-"));
    }

    #[tokio::test]
    async fn errors_and_structured_content_map_too() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = ToolContext::in_dir(dir.path());
        let failed = CallToolResult::error(vec![ContentBlock::text("no such page")]);
        let output = to_output(failed, "fetch-fetch", &ctx).await;
        assert!(!output.ok);
        assert_eq!(
            (output.content.as_str(), output.summary.as_str()),
            ("no such page", "error")
        );

        let mut structured = CallToolResult::success(vec![]);
        structured.structured_content = Some(json!({ "temperature": 21 }));
        let output = to_output(structured, "weather-now", &ctx).await;
        assert_eq!(output.content, r#"{"temperature":21}"#);
        assert_eq!(output.summary, "1 line");
    }
}
