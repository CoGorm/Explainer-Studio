//! Files for `xp new`.

use anyhow::{bail, Result};
use std::path::Path;

pub fn create(dir: &Path, slug: &str, title: &str) -> Result<()> {
    if !crate::is_valid_id(slug) {
        bail!("slug must match [a-z0-9-]+ (got '{slug}')");
    }
    if dir.exists() {
        bail!("{} already exists", dir.display());
    }
    std::fs::create_dir_all(dir.join("scene"))?;
    let manifest = serde_json::json!({
        "format": "xp/1",
        "runtime": "1",
        "slug": slug,
        "title": title,
        "summary": "",
        "audience": "",
        "voice": { "engine": "kokoro", "voice": "af_heart", "pace": 1.0 },
        "chapters": [
            { "id": "intro", "title": "Introduction", "goal": "Say what this explainer is about.",
              "cues": [
                { "id": "intro-1", "text": title, "visual": "The title fades in, centred." }
              ] }
        ]
    });
    std::fs::write(dir.join("explainer.json"), serde_json::to_string_pretty(&manifest)? + "\n")?;
    std::fs::write(
        dir.join("scene/index.js"),
        "import { defineScene } from \"xp:runtime/v1\";\nimport shared from \"./shared.js\";\nimport intro from \"./ch-intro.js\";\n\nexport default defineScene({ shared, chapters: [intro] });\n",
    )?;
    std::fs::write(
        dir.join("scene/shared.js"),
        "export default {\n  setup(stage) {\n    return { cx: stage.w / 2, cy: stage.h / 2 };\n  },\n};\n",
    )?;
    std::fs::write(
        dir.join("scene/ch-intro.js"),
        format!(
            "import {{ defineChapter, draw, ease }} from \"xp:runtime/v1\";\n\nexport default defineChapter({{\n  id: \"intro\",\n  render(t, ctx) {{\n    const p = ctx.progress(\"intro-1\", {{ dur: 1.2, ease: ease.out }});\n    draw.label(ctx.g, {title:?}, {{ x: ctx.shared.cx, y: ctx.shared.cy, size: ctx.theme.size.title, align: \"center\", alpha: p }});\n  }},\n}});\n"
        ),
    )?;
    Ok(())
}
