use super::*;

struct FakeDecoder;

impl crate::ports::VideoFrameDecoder for FakeDecoder {
    fn decode_frame(
        &self,
        _bytes: &[u8],
    ) -> Result<Option<crate::ports::DecodedVideoFrame>, AppError> {
        Ok(Some(crate::ports::DecodedVideoFrame {
            width: 2,
            height: 2,
            pixels: vec![0, 0, 0, 255, 255, 255, 127, 127, 127, 255, 0, 0],
        }))
    }
}

#[test]
fn a_video_frame_decoder_produces_a_thumbnail() {
    let policy = ThumbnailPolicy::from_config(160).unwrap();
    let thumbnail = video_thumbnail(&FakeDecoder, b"video", &policy);
    assert!(thumbnail.is_some_and(|bytes| !bytes.is_empty()));
}
