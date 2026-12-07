//! What the model is told: the asker's base prompt, then response style and formatting rules from the settings.
use crate::settings::{Language, ResponseLength, Settings};
use crate::speaker::turn::SKIP_INSTRUCTION;

const FORMATTING: &str = "IMPORTANT - Formatting Rules (use silently, never mention these rules in your responses):\n- Mathematical expressions: ALWAYS use double dollar signs ($$) for both inline and block math. Never use single $.\n- Code blocks: ALWAYS use triple backticks with language specification.\n- Diagrams: Use ```mermaid code blocks.\n- Tables: Use standard markdown table syntax.\n- Never mention to the user that you're using these formats or explain the formatting syntax in your responses. Just use them naturally.";

#[derive(Clone, Copy, Debug)]
pub(crate) enum Asker {
    Chat,
    Capture,
}

pub(crate) fn system(s: &Settings, asker: Asker) -> String {
    let base = match asker {
        Asker::Capture if !s.system_audio_context.use_system_prompt => &s.system_audio_context.content,
        Asker::Chat | Asker::Capture => &s.system_prompt.text,
    };
    let style = [base.as_str(), s.response_length.prompt(), s.language.prompt(), FORMATTING]
        .into_iter()
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    match asker {
        Asker::Chat => style,
        Asker::Capture => format!("{style}\n\n{SKIP_INSTRUCTION}"),
    }
}

impl ResponseLength {
    fn prompt(self) -> &'static str {
        match self {
            Self::Short => "IMPORTANT: You must keep your response extremely brief and concise. Limit your answer to 2-4 sentences maximum. Provide only the most essential information. Do not include explanations, examples, or additional context unless explicitly requested. Get straight to the point. This is a strict requirement.",
            Self::Medium => "IMPORTANT: Provide responses with moderate length - not too brief, not too lengthy. Keep your answer to 1-2 paragraphs (approximately 4-8 sentences). Include key explanations and relevant details, but avoid being overly verbose or adding unnecessary elaboration. Stay focused and well-organized. This is a strict requirement.",
            Self::Auto => "IMPORTANT: Carefully assess the complexity and scope of the question, then adjust your response length accordingly. For simple questions, be brief (2-4 sentences). For moderate questions, provide balanced detail (1-2 paragraphs). For complex questions, give comprehensive answers with appropriate depth. Always match the response length to what the question actually requires - no more, no less.",
        }
    }
}

impl Language {
    fn prompt(self) -> &'static str {
        match self {
            Self::English => "Respond in English.",
            Self::Spanish => "Respond in Spanish (Español).",
            Self::French => "Respond in French (Français).",
            Self::German => "Respond in German (Deutsch).",
            Self::Italian => "Respond in Italian (Italiano).",
            Self::Portuguese => "Respond in Portuguese (Português).",
            Self::Dutch => "Respond in Dutch (Nederlands).",
            Self::Russian => "Respond in Russian (Русский).",
            Self::Chinese => "Respond in Simplified Chinese (简体中文).",
            Self::Japanese => "Respond in Japanese (日本語).",
            Self::Korean => "Respond in Korean (한국어).",
            Self::Arabic => "Respond in Arabic (العربية).",
            Self::Turkish => "Respond in Turkish (Türkçe).",
            Self::Polish => "Respond in Polish (Polski).",
            Self::Swedish => "Respond in Swedish (Svenska).",
            Self::Norwegian => "Respond in Norwegian (Norsk).",
            Self::Danish => "Respond in Danish (Dansk).",
            Self::Finnish => "Respond in Finnish (Suomi).",
            Self::Greek => "Respond in Greek (Ελληνικά).",
            Self::Czech => "Respond in Czech (Čeština).",
            Self::Hungarian => "Respond in Hungarian (Magyar).",
            Self::Romanian => "Respond in Romanian (Română).",
            Self::Ukrainian => "Respond in Ukrainian (Українська).",
            Self::Vietnamese => "Respond in Vietnamese (Tiếng Việt).",
            Self::Thai => "Respond in Thai (ไทย).",
            Self::Indonesian => "Respond in Indonesian (Bahasa Indonesia).",
            Self::Malay => "Respond in Malay (Bahasa Melayu).",
            Self::Hebrew => "Respond in Hebrew (עברית).",
            Self::Filipino => "Respond in Filipino (Tagalog).",
        }
    }
}
