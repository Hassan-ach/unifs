use std::fmt;

use unifs_provider_api::{MimeType, ObjectName};
use unifs_support::Rng;
use unifs_types::CloudObjectName;

use crate::error::Error;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OperationId([u8; 16]);

impl OperationId {
    #[must_use]
    pub fn from_bytes(bytes: [u8; 16]) -> Self {
        Self(bytes)
    }

    pub fn random(rng: &mut dyn Rng) -> Result<Self, Error> {
        let mut bytes = [0u8; 16];
        rng.fill_bytes(&mut bytes)?;
        Ok(Self(bytes))
    }

    #[must_use]
    pub fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }

    #[must_use]
    pub fn to_hex(&self) -> String {
        self.0.iter().map(|byte| format!("{byte:02x}")).collect()
    }
}

impl fmt::Debug for OperationId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "OperationId({})", self.to_hex())
    }
}

pub struct ObjectNames {
    pub cloud: CloudObjectName,
    pub provider: ObjectName,
}

pub fn random_object_name(rng: &mut dyn Rng) -> Result<ObjectNames, Error> {
    let mut bytes = [0u8; 16];
    rng.fill_bytes(&mut bytes)?;
    let cloud = CloudObjectName::from_bytes(bytes);
    let text = cloud.to_lower_hex();
    let provider = ObjectName::from_bytes(text.as_bytes())?;
    Ok(ObjectNames { cloud, provider })
}

pub fn octet_stream_mime() -> Result<MimeType, Error> {
    Ok(MimeType::from_bytes(b"application/octet-stream")?)
}
