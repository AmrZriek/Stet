//! GGUF header/metadata reuse only: no tensor descriptors or payload are read.
use crate::EngineError;
use gguf_rs_lib::{format::GGUFHeader, metadata::Metadata, reader::GGUFReaderConfig};
use sha2::{Digest, Sha256};
use std::{
    fs::{File, OpenOptions},
    io::Read,
    path::Path,
};

pub struct OfflineTemplate {
    pub file: File,
    pub template: String,
    pub sha256: String,
    pub architecture: Option<String>,
}
fn template(reader: &mut impl Read) -> Result<(String, String, Option<String>), EngineError> {
    let header = GGUFHeader::read_from(reader).map_err(|_| EngineError::ModelMetadata)?;
    header
        .validate_comprehensive()
        .map_err(|_| EngineError::ModelMetadata)?;
    let limits = GGUFReaderConfig::default();
    let metadata = Metadata::read_from_with_limits(
        reader,
        header.metadata_kv_count,
        limits.max_metadata_size,
        limits.max_decoded_metadata_size,
    )
    .map_err(|_| EngineError::ModelMetadata)?;
    let template = metadata
        .get_string("tokenizer.chat_template")
        .filter(|s| !s.trim().is_empty())
        .ok_or(EngineError::UnsupportedTemplate)?
        .to_owned();
    let sha256 = format!("{:x}", Sha256::digest(template.as_bytes()));
    let architecture = metadata
        .get_string("general.architecture")
        .map(str::to_owned);
    Ok((template, sha256, architecture))
}
pub fn read(path: &Path) -> Result<OfflineTemplate, EngineError> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;
        // Freeze selected artifact against write/rename/delete while the backend owns it.
        options.share_mode(FILE_SHARE_READ);
    }
    let mut file = options.open(path).map_err(|_| EngineError::ModelMetadata)?;
    let (template, sha256, architecture) = template(&mut file)?;
    Ok(OfflineTemplate {
        file,
        template,
        sha256,
        architecture,
    })
}

pub(crate) fn server_template_matches(embedded: &str, reported: &str) -> bool {
    if embedded == reported {
        return true;
    }
    // llama.cpp b11960's Jinja lexer returns its source through /props: it converts
    // CRLF/CR to LF, then removes exactly one final LF when the original ended in LF.
    // Compare that exact representation, never trim arbitrary whitespace or template code.
    let mut lexer_source = embedded.replace("\r\n", "\n").replace('\r', "\n");
    if embedded.ends_with('\n') {
        lexer_source.pop();
    }
    lexer_source == reported
}

#[cfg(test)]
mod tests {
    use super::*;
    use gguf_rs_lib::{builder::GGUFBuilder, metadata::MetadataValue};
    use std::io::Cursor;
    #[test]
    fn server_identity_accepts_only_exact_source_or_the_llama_jinja_lexer_representation() {
        let embedded = "{{ messages }}\r\n{%- endif -%}\r\n";
        assert!(server_template_matches(embedded, embedded));
        assert!(server_template_matches(
            embedded,
            "{{ messages }}\n{%- endif -%}"
        ));
        assert!(server_template_matches(
            "{{ messages }}\n\n",
            "{{ messages }}\n"
        ));
        for changed in ["{{ messages }}", " {{ messages }}", "{{ other }}\n"] {
            assert!(!server_template_matches("{{ messages }}\n\n", changed));
        }
        assert!(!server_template_matches(
            "{{ messages }} ",
            "{{ messages }}"
        ));
    }
    #[test]
    fn embedded_template_is_exact_and_hash_changes_on_whitespace() {
        for value in ["{{ messages }}\r\n", "{{ messages }}\n"] {
            let (bytes, _) = GGUFBuilder::simple("fixture", "metadata only")
                .add_metadata(
                    "tokenizer.chat_template",
                    MetadataValue::String(value.into()),
                )
                .build_to_bytes()
                .unwrap();
            let (actual, hash, architecture) = template(&mut Cursor::new(bytes)).unwrap();
            assert_eq!(actual, value);
            assert_eq!(hash, format!("{:x}", Sha256::digest(value.as_bytes())));
            assert_eq!(architecture, None);
        }
        assert_ne!(
            Sha256::digest(b"{{ messages }}\r\n"),
            Sha256::digest(b"{{ messages }}\n")
        );
    }
    #[test]
    fn architecture_is_optional_and_never_blocks_template_admission() {
        for (architecture, expected) in [
            (Some("lfm3"), Some("lfm3")),
            (Some("llama"), Some("llama")),
            (None, None),
        ] {
            let mut builder = GGUFBuilder::simple("fixture", "metadata only").add_metadata(
                "tokenizer.chat_template",
                MetadataValue::String("{{ messages }}".into()),
            );
            if let Some(architecture) = architecture {
                builder = builder.add_metadata(
                    "general.architecture",
                    MetadataValue::String(architecture.into()),
                );
            }
            let (bytes, _) = builder.build_to_bytes().unwrap();
            let (_, _, actual) = template(&mut Cursor::new(bytes)).unwrap();
            assert_eq!(actual.as_deref(), expected);
        }
        let (bytes, _) = GGUFBuilder::simple("fixture", "metadata only")
            .add_metadata(
                "tokenizer.chat_template",
                MetadataValue::String("{{ messages }}".into()),
            )
            .add_metadata("general.architecture", MetadataValue::U32(1))
            .build_to_bytes()
            .unwrap();
        let (_, _, actual) = template(&mut Cursor::new(bytes)).unwrap();
        assert_eq!(actual, None);
    }
    #[test]
    fn missing_wrong_type_empty_or_broken_metadata_never_falls_back() {
        for value in [
            None,
            Some(MetadataValue::U32(1)),
            Some(MetadataValue::String(" \n".into())),
        ] {
            let mut builder = GGUFBuilder::simple("fixture", "metadata only");
            if let Some(value) = value {
                builder = builder.add_metadata("tokenizer.chat_template", value);
            }
            let (bytes, _) = builder.build_to_bytes().unwrap();
            assert_eq!(
                template(&mut Cursor::new(bytes)).map(|(template, sha256, _)| (template, sha256)),
                Err(EngineError::UnsupportedTemplate)
            );
        }
        assert_eq!(
            template(&mut Cursor::new(b"GGUF")).map(|(template, sha256, _)| (template, sha256)),
            Err(EngineError::ModelMetadata)
        );
    }
}
