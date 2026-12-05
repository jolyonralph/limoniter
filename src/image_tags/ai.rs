//! What counts as evidence that AI made or changed a picture, from recorded metadata only (never the pixels).

use crate::i18n::tf;
use crate::image_meta::{Ai, AiKind};

/// The evidence found so far.
#[derive(Default)]
pub struct Evidence {
    generated: Vec<String>,
    edited: Vec<String>,
}

impl Evidence {
    pub fn add(&mut self, kind: AiKind, text: String) {
        let list = match kind {
            AiKind::Generated => &mut self.generated,
            AiKind::Edited => &mut self.edited,
        };
        if !list.contains(&text) {
            list.push(text);
        }
    }
    /// Generated wins over edited; the evidence listed is that of the winning kind first, then the other's.
    pub fn finish(self) -> Option<Ai> {
        if !self.generated.is_empty() {
            let mut evidence = self.generated;
            evidence.extend(self.edited);
            Some(Ai { kind: AiKind::Generated, evidence })
        } else if !self.edited.is_empty() {
            Some(Ai { kind: AiKind::Edited, evidence: self.edited })
        } else {
            None
        }
    }
}

/// An IPTC Digital Source Type value (a URI such as `http://cv.iptc.org/newscodes/digitalsourcetype/trainedAlgorithmicMedia`,
/// or just the last word) as what it says about AI.
pub fn source_type(value: &str) -> Option<(AiKind, String)> {
    let v = value.trim().trim_end_matches('/');
    let last = v.rsplit(['/', '#']).next().unwrap_or(v);
    let kind = match last.to_ascii_lowercase().as_str() {
        "trainedalgorithmicmedia" | "algorithmicmedia" => AiKind::Generated,
        "compositewithtrainedalgorithmicmedia" | "compositesynthetic" | "algorithmicallyenhanced" => AiKind::Edited,
        _ => return None,
    };
    Some((kind, last.to_string()))
}

/// Generators named by a program or creator field: needles are matched word-bounded and lower-case. Plain "Adobe
/// Photoshop" is not among them, nor ordinary words ("flux", "imagen" alone).
const GENERATORS: &[(&str, &str)] = &[
    ("midjourney", "Midjourney"),
    ("dall-e", "DALL·E"),
    ("dall·e", "DALL·E"),
    ("dall e", "DALL·E"),
    ("dalle", "DALL·E"),
    ("stable diffusion", "Stable Diffusion"),
    ("stable-diffusion", "Stable Diffusion"),
    ("stablediffusion", "Stable Diffusion"),
    ("sdxl", "Stable Diffusion XL"),
    ("adobe firefly", "Adobe Firefly"),
    ("firefly", "Adobe Firefly"),
    ("google imagen", "Google Imagen"),
    ("imagen 2", "Google Imagen"),
    ("imagen 3", "Google Imagen"),
    ("imagen 4", "Google Imagen"),
    ("imagen-3", "Google Imagen"),
    ("imagen-4", "Google Imagen"),
    ("flux.1", "FLUX"),
    ("flux 1", "FLUX"),
    ("flux-dev", "FLUX"),
    ("flux-schnell", "FLUX"),
    ("flux pro", "FLUX"),
    ("black forest labs", "FLUX (Black Forest Labs)"),
    ("leonardo.ai", "Leonardo.Ai"),
    ("leonardo ai", "Leonardo.Ai"),
    ("novelai", "NovelAI"),
    ("novel ai", "NovelAI"),
    ("ideogram", "Ideogram"),
    ("comfyui", "ComfyUI"),
    ("automatic1111", "AUTOMATIC1111"),
    ("invokeai", "InvokeAI"),
    ("fooocus", "Fooocus"),
    ("dreamstudio", "DreamStudio"),
    ("nightcafe", "NightCafe"),
    ("bing image creator", "Bing Image Creator"),
    ("craiyon", "Craiyon"),
    ("starryai", "StarryAI"),
    ("playground ai", "Playground AI"),
    ("recraft", "Recraft"),
    ("gpt-image", "OpenAI GPT Image"),
    ("civitai", "Civitai"),
];

/// Names a generator word-bounded (the characters either side aren't letters or digits).
pub fn generator_name(text: &str) -> Option<&'static str> {
    find_word(text, GENERATORS)
}

/// Names the pure generators that can sign a C2PA claim too ("OpenAI", "ChatGPT").
pub fn claim_generator_name(text: &str) -> Option<&'static str> {
    generator_name(text).or_else(|| find_word(text, &[("openai", "OpenAI"), ("chatgpt", "ChatGPT"), ("sora", "Sora")]))
}

fn find_word(text: &str, list: &[(&'static str, &'static str)]) -> Option<&'static str> {
    let lower = text.to_lowercase();
    for (needle, name) in list {
        let mut from = 0;
        while let Some(i) = lower[from..].find(needle) {
            let start = from + i;
            let end = start + needle.len();
            let before = lower[..start].chars().next_back();
            let after = lower[end..].chars().next();
            if !before.is_some_and(|c| c.is_alphanumeric()) && !after.is_some_and(|c| c.is_alphanumeric()) {
                return Some(name);
            }
            from = start + needle.len().max(1);
            if from >= lower.len() {
                break;
            }
        }
    }
    None
}

/// Photoshop's and others' AI editing features named in history or actions.
pub fn editing_feature(text: &str) -> Option<&'static str> {
    let lower = text.to_lowercase();
    for (needle, name) in [
        ("generative fill", "Generative Fill"),
        ("generative expand", "Generative Expand"),
        ("generative remove", "Generative Remove"),
        ("generative recolor", "Generative Recolor"),
        ("generative upscale", "Generative Upscale"),
        ("firefly.generative", "Generative Fill"),
        ("generativefill", "Generative Fill"),
        ("generativeexpand", "Generative Expand"),
    ] {
        if lower.contains(needle) {
            return Some(name);
        }
    }
    None
}

/// Whether a text looks like an AUTOMATIC1111 / Forge "parameters" block.
fn is_sd_parameters(text: &str) -> bool {
    (text.contains("Steps:") && (text.contains("Sampler:") || text.contains("CFG scale:") || text.contains("Seed:")))
        || text.contains("Model hash:")
}

/// A format's own text field (PNG text, GIF comment, JPEG COM, a WebP's field) as evidence.
pub fn from_text(place: &str, key: &str, text: &str, ev: &mut Evidence) {
    let k = key.to_ascii_lowercase();
    let t = text.trim();
    let place = if place.is_empty() { "Text".to_string() } else { place.to_string() };
    if is_sd_parameters(t) && (k == "parameters" || k.is_empty() || k == "comment" || k == "usercomment" || k == "description" || t.contains("Steps:")) {
        let which = if t.contains("Forge") { "Forge" } else { "AUTOMATIC1111" };
        ev.add(AiKind::Generated, tf!("{place}: {key} holds Stable Diffusion settings (Steps, Sampler or Model hash; {which} style)"));
        return;
    }
    if (k == "prompt" || k == "workflow") && t.starts_with('{') {
        let comfy = t.contains("\"class_type\"") || t.contains("\"nodes\"") || t.contains("\"inputs\"");
        if comfy {
            ev.add(AiKind::Generated, tf!("{place}: {key} holds a ComfyUI graph"));
            return;
        }
    }
    if matches!(k.as_str(), "dream" | "sd-metadata" | "invokeai_metadata" | "invokeai_graph" | "invokeai") {
        ev.add(AiKind::Generated, tf!("{place}: {key} holds InvokeAI settings"));
        return;
    }
    if k == "software" && generator_name(t).is_some() {
        let g = generator_name(t).unwrap_or("");
        ev.add(AiKind::Generated, tf!("{place}: Software is {t} ({g})"));
        return;
    }
    if matches!(k.as_str(), "comment" | "description") && t.starts_with('{') && t.contains("\"uc\"") && t.contains("\"steps\"") {
        ev.add(AiKind::Generated, tf!("{place}: {key} holds NovelAI settings (prompt, uc, steps)"));
        return;
    }
    if matches!(k.as_str(), "comment" | "description" | "title") && midjourney_job(t) {
        ev.add(AiKind::Generated, tf!("{place}: {key} has a Midjourney Job ID"));
        return;
    }
    if matches!(k.as_str(), "creator" | "creator tool" | "creatortool" | "source" | "generator" | "producer" | "author" | "model" | "agent") {
        if let Some(g) = generator_name(t) {
            ev.add(AiKind::Generated, tf!("{place}: {key} names {g}"));
        } else if let Some(f) = editing_feature(t) {
            ev.add(AiKind::Edited, tf!("{place}: {key} names {f}"));
        }
        return;
    }
    if let Some(f) = editing_feature(t) {
        ev.add(AiKind::Edited, tf!("{place}: {key} names {f}"));
    }
}

/// Midjourney's description ends "Job ID: " and a UUID.
pub fn midjourney_job(text: &str) -> bool {
    let Some(i) = text.find("Job ID") else { return false };
    let tail: String = text[i + 6..].chars().skip_while(|c| *c == ':' || c.is_whitespace()).take(36).collect();
    let b = tail.as_bytes();
    b.len() == 36 && [8, 13, 18, 23].iter().all(|&i| b[i] == b'-') && b.iter().enumerate().all(|(i, c)| [8, 13, 18, 23].contains(&i) || c.is_ascii_hexdigit())
}
