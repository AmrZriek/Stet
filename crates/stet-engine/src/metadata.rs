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
}
fn template(reader: &mut impl Read) -> Result<(String, String), EngineError> {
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
    Ok((template, sha256))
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
    let (template, sha256) = template(&mut file)?;
    Ok(OfflineTemplate {
        file,
        template,
        sha256,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use gguf_rs_lib::{builder::GGUFBuilder, metadata::MetadataValue};
    use std::io::Cursor;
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
            let (actual, hash) = template(&mut Cursor::new(bytes)).unwrap();
            assert_eq!(actual, value);
            assert_eq!(hash, format!("{:x}", Sha256::digest(value.as_bytes())));
        }
        assert_ne!(
            Sha256::digest(b"{{ messages }}\r\n"),
            Sha256::digest(b"{{ messages }}\n")
        );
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
                template(&mut Cursor::new(bytes)),
                Err(EngineError::UnsupportedTemplate)
            );
        }
        assert_eq!(
            template(&mut Cursor::new(b"GGUF")),
            Err(EngineError::ModelMetadata)
        );
    }
}
