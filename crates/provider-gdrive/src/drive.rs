use provider_api::{validate_object_info, Error, ObjectInfo, ProviderObjectId, ProviderTimestamp};
use serde::Deserialize;

pub(crate) const FOLDER_MIME_TYPE: &str = "application/vnd.google-apps.folder";

macro_rules! file_fields {
    () => {
        "id,name,mimeType,size,md5Checksum,createdTime,modifiedTime,trashed"
    };
}

pub(crate) const FILE_FIELDS: &str = file_fields!();

pub(crate) const LIST_FIELDS: &str = concat!("nextPageToken,files(", file_fields!(), ")");

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DriveFile {
    id: String,

    name: String,

    #[serde(default)]
    mime_type: Option<String>,

    #[serde(default)]
    size: Option<String>,

    #[serde(default)]
    md5_checksum: Option<String>,

    #[serde(default)]
    created_time: Option<String>,

    #[serde(default)]
    modified_time: Option<String>,

    #[serde(default)]
    trashed: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DriveList {
    #[serde(default)]
    files: Vec<DriveFile>,

    #[serde(default)]
    next_page_token: Option<String>,
}

impl DriveList {
    pub(crate) fn into_parts(self) -> (Vec<DriveFile>, Option<String>) {
        (self.files, self.next_page_token)
    }
}

impl DriveFile {
    pub(crate) fn id(&self) -> &str {
        &self.id
    }

    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    pub(crate) fn is_trashed(&self) -> bool {
        self.trashed
    }

    pub(crate) fn is_folder(&self) -> bool {
        self.mime_type.as_deref() == Some(FOLDER_MIME_TYPE)
    }

    pub(crate) fn has_complete_metadata(&self) -> bool {
        self.size.is_some() && self.created_time.is_some() && self.modified_time.is_some()
    }

    pub(crate) fn has_location_timestamps(&self) -> bool {
        self.created_time.is_some() && self.modified_time.is_some()
    }

    pub(crate) fn folder_election_info(&self) -> Result<ObjectInfo, Error> {
        let provider_object_id = ProviderObjectId::parse_bytes(self.id.as_bytes())
            .map_err(|_| Error::object_id_invalid())?;
        Ok(ObjectInfo {
            provider_object_id: provider_object_id.as_str().as_bytes().to_vec(),
            name: self.name.as_bytes().to_vec(),
            size: 0,
            created_at: self.provider_timestamp(self.created_time.as_deref())?,
            modified_at: self.provider_timestamp(self.modified_time.as_deref())?,
            checksum: None,
        })
    }

    pub(crate) fn object_info(&self) -> Result<ObjectInfo, Error> {
        let provider_object_id = ProviderObjectId::parse_bytes(self.id.as_bytes())
            .map_err(|_| Error::object_id_invalid())?;
        let size = match &self.size {
            Some(text) => text.parse::<u64>().map_err(|_| Error::internal())?,
            None => 0,
        };
        let created_at = self.provider_timestamp(self.created_time.as_deref())?;
        let modified_at = self.provider_timestamp(self.modified_time.as_deref())?;
        let checksum = match &self.md5_checksum {
            Some(text) => Some(provider_api::ProviderHash {
                algorithm: provider_api::ProviderChecksumAlg::Md5,
                digest: decode_md5(text)?,
            }),
            None => None,
        };
        let info = ObjectInfo {
            provider_object_id: provider_object_id.as_str().as_bytes().to_vec(),
            name: self.name.as_bytes().to_vec(),
            size,
            created_at,
            modified_at,
            checksum,
        };
        validate_object_info(&info)
    }

    fn provider_timestamp(&self, text: Option<&str>) -> Result<ProviderTimestamp, Error> {
        let text = text.ok_or_else(Error::internal)?;
        Ok(ProviderTimestamp::from_provider_string(text.to_owned()))
    }
}

fn decode_md5(text: &str) -> Result<Vec<u8>, Error> {
    if text.len() != 32 {
        return Err(Error::checksum_invalid());
    }
    let bytes = text.as_bytes();
    let mut digest = Vec::with_capacity(16);
    for pair in bytes.chunks(2) {
        let [high, low] = pair else {
            return Err(Error::checksum_invalid());
        };
        let high = hex_value(*high).ok_or_else(Error::checksum_invalid)?;
        let low = hex_value(*low).ok_or_else(Error::checksum_invalid)?;
        digest.push((high << 4) | low);
    }
    Ok(digest)
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}
