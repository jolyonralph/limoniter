//! Format, Convert: Base64 to and from text, and the list of conversions (XML, JSON, YAML and TOML, URL encoding and
//! HTML entities are done in `convert_data`).
//!
//! The XML conversions, and the one convention they follow, are in `convert_data` (see "XML" there).

use crate::convert_data;

/// One of the conversions in Format, Convert.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Conversion {
    Base64Encode,
    Base64Decode,
    JsonToXml,
    XmlToJson,
    XmlToYaml,
    YamlToXml,
    XmlToToml,
    TomlToXml,
    JsonToYaml,
    YamlToJson,
    JsonToToml,
    TomlToJson,
    YamlToToml,
    TomlToYaml,
    JsonSortKeys,
    UrlEncode,
    UrlDecode,
    FormEncode,
    FormDecode,
    HtmlEncode,
    HtmlEncodeAll,
    HtmlDecode,
}

impl Conversion {
    pub fn title(self) -> &'static str {
        match self {
            Conversion::Base64Encode => "Base64 encode",
            Conversion::Base64Decode => "Base64 decode",
            Conversion::JsonToXml => "JSON to XML",
            Conversion::XmlToJson => "XML to JSON",
            Conversion::XmlToYaml => "XML to YAML",
            Conversion::YamlToXml => "YAML to XML",
            Conversion::XmlToToml => "XML to TOML",
            Conversion::TomlToXml => "TOML to XML",
            Conversion::JsonToYaml => "JSON to YAML",
            Conversion::YamlToJson => "YAML to JSON",
            Conversion::JsonToToml => "JSON to TOML",
            Conversion::TomlToJson => "TOML to JSON",
            Conversion::YamlToToml => "YAML to TOML",
            Conversion::TomlToYaml => "TOML to YAML",
            Conversion::JsonSortKeys => "JSON, keys sorted",
            Conversion::UrlEncode => "URL encode",
            Conversion::UrlDecode => "URL decode",
            Conversion::FormEncode => "URL encode, space as +",
            Conversion::FormDecode => "URL decode, + as space",
            Conversion::HtmlEncode => "HTML entities encode",
            Conversion::HtmlEncodeAll => "HTML entities encode, all non-ASCII",
            Conversion::HtmlDecode => "HTML entities decode",
        }
    }

    /// The text converted, with a note on what the other format couldn't keep, if anything, or what's wrong with it.
    pub fn apply_noted(self, text: &str) -> Result<(String, Option<String>), String> {
        match self {
            Conversion::JsonToXml => convert_data::json_to_xml_text(text),
            Conversion::XmlToJson => convert_data::xml_to_json_text(text),
            Conversion::XmlToYaml => convert_data::xml_to_yaml_text(text),
            Conversion::YamlToXml => convert_data::yaml_to_xml_text(text),
            Conversion::XmlToToml => convert_data::xml_to_toml_text(text),
            Conversion::TomlToXml => convert_data::toml_to_xml_text(text),
            other => other.apply_plain(text).map(|converted| (converted, None)),
        }
    }

    fn apply_plain(self, text: &str) -> Result<String, String> {
        match self {
            Conversion::Base64Encode => Ok(base64_encode(text.as_bytes(), true)),
            Conversion::Base64Decode => base64_decode_text(text),
            Conversion::JsonToXml | Conversion::XmlToJson | Conversion::XmlToYaml | Conversion::YamlToXml | Conversion::XmlToToml | Conversion::TomlToXml => unreachable!("handled by apply_noted"),
            Conversion::JsonToYaml => convert_data::json_to_yaml_text(text),
            Conversion::YamlToJson => convert_data::yaml_to_json_text(text),
            Conversion::JsonToToml => convert_data::json_to_toml_text(text),
            Conversion::TomlToJson => convert_data::toml_to_json_text(text),
            Conversion::YamlToToml => convert_data::yaml_to_toml_text(text),
            Conversion::TomlToYaml => convert_data::toml_to_yaml_text(text),
            Conversion::JsonSortKeys => convert_data::json_sorted_text(text),
            Conversion::UrlEncode => Ok(convert_data::url_encode(text, false)),
            Conversion::UrlDecode => convert_data::url_decode(text, false),
            Conversion::FormEncode => Ok(convert_data::url_encode(text, true)),
            Conversion::FormDecode => convert_data::url_decode(text, true),
            Conversion::HtmlEncode => Ok(convert_data::html_encode(text, false)),
            Conversion::HtmlEncodeAll => Ok(convert_data::html_encode(text, true)),
            Conversion::HtmlDecode => Ok(convert_data::html_decode(text)),
        }
    }
}

const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// The bytes as Base64 (RFC 4648), with `=` padding, in lines of 76 characters when `wrap` is set, as MIME has them.
pub fn base64_encode(bytes: &[u8], wrap: bool) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4 + bytes.len() / 57 * 2);
    for (index, chunk) in bytes.chunks(3).enumerate() {
        if wrap && index > 0 && index % 19 == 0 {
            out.push('\n');
        }
        let n = chunk.iter().enumerate().fold(0u32, |n, (i, b)| n | (u32::from(*b) << (16 - 8 * i)));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(BASE64[(n >> (18 - 6 * i) & 0x3F) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Base64 back to its bytes. Spaces and line ends are passed over, the URL-safe letters `-` and `_` are taken for
/// `+` and `/`, and the padding can be left off.
pub fn base64_decode(text: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let mut bits = 0u32;
    let mut count = 0;
    let mut padding = 0;
    for (index, c) in text.chars().enumerate() {
        let value = match c {
            'A'..='Z' => c as u32 - 'A' as u32,
            'a'..='z' => c as u32 - 'a' as u32 + 26,
            '0'..='9' => c as u32 - '0' as u32 + 52,
            '+' | '-' => 62,
            '/' | '_' => 63,
            '=' => {
                padding += 1;
                continue;
            }
            c if c.is_whitespace() => continue,
            other => return Err(crate::i18n::tf!("\u{201C}{other}\u{201D} (character {}) isn't used in Base64.", index + 1)),
        };
        if padding > 0 {
            return Err(crate::i18n::tr("There's more after the = at the end.").into());
        }
        bits = bits << 6 | value;
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
            bits &= (1 << count) - 1;
        }
    }
    if count == 6 {
        return Err(crate::i18n::tr("The Base64 is one letter too long or short: it can't end there.").into());
    }
    Ok(out)
}

/// Base64 back to text, if what it holds is UTF-8.
pub fn base64_decode_text(text: &str) -> Result<String, String> {
    let bytes = base64_decode(text)?;
    String::from_utf8(bytes).map_err(|_| crate::i18n::tr("It decodes, but to bytes that aren't UTF-8 text, so it can't be put in the document. Save it to a file instead.").into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_rfc_4648() {
        // RFC 4648, section 10.
        for (plain, coded) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foob", "Zm9vYg=="), ("fooba", "Zm9vYmE="), ("foobar", "Zm9vYmFy")] {
            assert_eq!(base64_encode(plain.as_bytes(), true), coded);
            assert_eq!(base64_decode_text(coded).unwrap(), plain);
        }
    }

    #[test]
    fn base64_wraps_at_76_and_reads_its_own_lines_back() {
        let bytes: Vec<u8> = (0..=255).collect();
        let coded = base64_encode(&bytes, true);
        assert!(coded.lines().all(|line| line.len() <= 76));
        assert_eq!(coded.lines().next().unwrap().len(), 76);
        assert_eq!(base64_decode(&coded).unwrap(), bytes);
        assert!(!base64_encode(&bytes, false).contains('\n'));
    }

    #[test]
    fn base64_takes_url_safe_letters_and_missing_padding() {
        assert_eq!(base64_decode("-_8").unwrap(), [0xFB, 0xFF]);
        assert_eq!(base64_decode("Zm9vYg").unwrap(), b"foob");
    }

    #[test]
    fn base64_says_what_is_wrong() {
        assert!(base64_decode("Zm9v!").unwrap_err().contains('!'));
        assert!(base64_decode("Zm9vY").is_err());
        assert!(base64_decode("Zg==Zg==").is_err());
        assert!(base64_decode_text("/w==").unwrap_err().contains("UTF-8"));
    }
}
