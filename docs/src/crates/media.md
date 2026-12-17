# media

## Purpose

`media` reads file bytes and returns media facts: a MIME type detected from content, image or video dimensions and duration, and a JPEG thumbnail. It accepts either encoded image bytes or a decoded RGB frame.

It does not open files, fetch from a provider, decode video frames, store results, or read configuration. `app` supplies the bytes, a frame decoder and the thumbnail edge.

```mermaid
flowchart LR
    IN["encoded image bytes or RgbFrame"] --> MEDIA["media"]
    APP["app supplies bytes,<br/>frame decoder, thumbnail edge"] --> MEDIA
    MEDIA --> OUT1["MIME type"]
    MEDIA --> OUT2["dimensions and duration"]
    MEDIA --> OUT3["JPEG thumbnail"]
```

## Position in the workspace

The only workspace dependency is [`types`](types.md), for `MediaMetadata`, `ErrorKind` and `THUMBNAIL_MAX_BYTES`. External dependencies are `image` 0.25 with default features off and `png`, `jpeg`, `gif`, `webp`, `bmp`, `tiff` enabled, plus `infer`, `kamadak-exif` and `thiserror` (`crates/media/Cargo.toml`).

[`app`](app.md) is the only dependent. `crates/app/src/files/upload.rs` reads the first `transport.piece_size` bytes, then calls `detect_mime`, `probe_media` and `render_thumbnail`, and stores the resulting `MediaMetadata` and thumbnail. For video, `app` decodes a frame through the `VideoFrameDecoder` port and renders it with `RgbFrame` and `render_frame_thumbnail` (`crates/app/src/files/mod.rs::video_thumbnail`). [`ui-nsh`](ui-nsh.md) never links `media`; it receives thumbnail bytes in protocol messages.

```mermaid
flowchart LR
    APP["app"] --> DM["detect_mime"]
    APP --> PM["probe_media"]
    APP --> RT["render_thumbnail"]
    APP --> RF["render_frame_thumbnail"]
    APP --> VD["VideoFrameDecoder port"]
    NSH["ui-nsh"] -.->|"no link"| MEDIA["media"]
```

<!-- dependency-graph -->

## Dependency graph

Direct workspace dependencies and dependents, read from the Cargo manifests.

```mermaid
flowchart LR
    types --> media
    media --> app
    app["app"]
    media["media"]
    types["types"]
```

## Main types and traits

| Name | Rustdoc | Role |
| --- | --- | --- |
| `ThumbnailPolicy` | [`ThumbnailPolicy`](../api/media/struct.ThumbnailPolicy.html) | Validated long-edge and byte budget for thumbnails. |
| `Thumbnail` | [`Thumbnail`](../api/media/struct.Thumbnail.html) | Encoded JPEG bytes with width and height. |
| `RgbFrame` | [`RgbFrame`](../api/media/struct.RgbFrame.html) | Borrowed 8-bit RGB frame with checked dimensions and length. |
| `MediaProbe` | [`MediaProbe`](../api/media/struct.MediaProbe.html) | Kind, MIME type and `MediaMetadata` for probed bytes. |
| `MediaKind` | [`MediaKind`](../api/media/enum.MediaKind.html) | `Image` or `Video`. |
| `Error` | [`Error`](../api/media/struct.Error.html) | Copy error value with a stable code, an `ErrorKind` and an `ErrorDetail`. |
| `ErrorDetail` | [`ErrorDetail`](../api/media/enum.ErrorDetail.html) | Per-constructor diagnostic tag inside `Error`. |
| `detect_mime` | [`detect_mime`](../api/media/fn.detect_mime.html) | Content-sniffed MIME type, or `None`. |
| `probe_media` | [`probe_media`](../api/media/fn.probe_media.html) | Validates media bytes and returns a `MediaProbe`. |
| `render_thumbnail` | [`render_thumbnail`](../api/media/fn.render_thumbnail.html) | Decodes image bytes and encodes a bounded JPEG thumbnail. |
| `render_frame_thumbnail` | [`render_frame_thumbnail`](../api/media/fn.render_frame_thumbnail.html) | Encodes a bounded JPEG thumbnail from an `RgbFrame`. |

```mermaid
classDiagram
    class ThumbnailPolicy {
      long edge
      byte budget
    }
    class Thumbnail {
      JPEG bytes
      width
      height
    }
    class RgbFrame {
      width
      height
      pixels
    }
    class MediaProbe {
      MediaKind
      MIME type
      MediaMetadata
    }
    class MediaKind {
      <<enumeration>>
      Image
      Video
    }
    class Error {
      code
      ErrorKind
      ErrorDetail
    }
    ThumbnailPolicy --> Thumbnail : limits
    RgbFrame --> Thumbnail : render_frame_thumbnail
    MediaProbe --> MediaKind
    MediaProbe --> Error : probe failures
    Thumbnail --> Error
```

## How it works

### MIME detection

`detect_mime` first calls `image::guess_format` and accepts only the six supported image formats, returning the format's MIME type. Otherwise it asks `infer` and accepts the result only when it starts with `image/` or `video/`. It returns `None` for everything else.

### Image probing

1. `image::guess_format` identifies a format. A format outside the supported list returns `media.format.unsupported`.
2. `ImageReader::into_dimensions` reads the header dimensions; failure is `media.image.corrupt`.
3. Zero width or height is corrupt; an edge above 65 535 or more than 100 000 000 pixels is `media.source.too_large`.
4. EXIF orientation is read with `kamadak-exif`; the four 90/270-degree orientations swap width and height.
5. The probe reports `MediaKind::Image`, the format MIME type, and width and height with no duration.

### Video probing

`probe_media` sends bytes to the video path only when `infer` reports `video/mp4` or `video/quicktime`. Any other `video/*` type returns `media.video.unsupported`.

The parser walks ISO base media boxes:

1. The first box must be `ftyp`. The brand `qt  ` reports `video/quicktime`; 16 listed brands report `video/mp4`; any other brand returns `media.video.unsupported`.
2. A `moov` box is required.
3. `mvhd` supplies the timescale and duration. Version 0 reads 32-bit values, version 1 reads 64-bit values, and any other version is corrupt. A zero timescale is corrupt. A zero duration or the all-ones sentinel becomes `None`.
4. The first `trak` whose `mdia/hdlr` handler is `vide` supplies dimensions from `tkhd`, which stores 16.16 fixed-point values; the fraction is discarded.
5. Zero dimensions are corrupt; the same edge and pixel limits as images apply.

Duration is converted with integer division, so it is floored to whole milliseconds.

### Thumbnail from image bytes

```mermaid
flowchart TD
    A["image bytes"] --> B["guess format, require a supported image"]
    B --> C["read and check source dimensions"]
    C --> D["decode with Limits: edge 65535, alloc 256 MiB"]
    D --> E["apply EXIF orientation"]
    E --> F["composite alpha over white"]
    F --> G["scale long edge to policy, never enlarge"]
    G --> H["resize with FilterType::Triangle"]
    H --> I["encode JPEG at 85, 75, 65, 55, 45, 35"]
    I --> J{"within byte budget?"}
    J -->|yes| K["Thumbnail"]
    J -->|no| L{"already 1x1?"}
    L -->|yes| M["media.thumbnail.budget_unreachable"]
    L -->|no| N["shrink both edges to three quarters"]
    N --> H
```

1. Guess the format and require a supported image format.
2. Read and check the source dimensions before decoding.
3. Decode with `image` `Limits`: maximum edge 65 535 and maximum allocation 256 MiB.
4. Apply EXIF orientation to the decoded pixels.
5. Composite alpha over white.
6. Scale so the long edge is at most the policy edge. A source that already fits is not enlarged.
7. Resize with `FilterType::Triangle`.
8. Encode JPEG at quality 85, 75, 65, 55, 45, 35 and stop at the first result within the byte budget.
9. If no quality fits, shrink both edges to three quarters (minimum 1) and repeat. A 1x1 result that still exceeds the budget returns `media.thumbnail.budget_unreachable`.

### Thumbnail from a frame

`RgbFrame::new` rejects zero dimensions, an edge above 65 535, more than 100 000 000 pixels, and a pixel buffer whose length is not exactly `width * height * 3`. `render_frame_thumbnail` copies the pixels into an `RgbImage` and runs the same scale and encode loop. Video decoding itself happens outside this crate.

The diagram shows the probe decision path and the two thumbnail entry points that `app` selects from the probe kind.

```mermaid
flowchart TD
    A["bytes"] --> G{"image format supported?"}
    G -->|yes| PI["probe_image"]
    G -->|recognized but not supported| U["media.format.unsupported"]
    G -->|no| INF{"infer MIME"}
    INF -->|mp4 or quicktime| PV["probe_video"]
    INF -->|other video type| VU["media.video.unsupported"]
    INF -->|other| U
    PI --> MP["MediaProbe"]
    PV --> MP
    MP --> K{"MediaKind"}
    K -->|Image| RT["render_thumbnail"]
    K -->|Video| RF["render_frame_thumbnail"]
    RT --> TH["Thumbnail image/jpeg"]
    RF --> TH
```

## Key design decisions

- **MIME by content.** `detect_mime` ignores file extensions and declared types, so the stored MIME type describes the bytes.
- **JPEG only.** Every thumbnail is `image/jpeg` at one of six qualities. The UI and the vault store one format and do not negotiate image codecs.
- **Quality before resolution.** The encoder lowers quality first, then resolution. A thumbnail therefore keeps its configured long edge whenever the byte budget allows.
- **No enlargement.** A small source is re-encoded at its own size, so thumbnails never upscale and never waste bytes.
- **Orientation is applied twice on purpose.** Probed dimensions are display dimensions, and rendered pixels are rotated to match, so metadata and thumbnail agree.
- **Alpha over white.** JPEG has no alpha channel, and compositing over white gives a predictable background instead of black.
- **Bounded decode.** Source dimensions and an allocation limit are checked before and during decode, so a small file cannot request unbounded memory.
- **A hand-written MP4 reader.** Only boxes needed for brand, duration and video dimensions are parsed. The crate avoids a video decoder dependency, and containers it does not parse are rejected instead of guessed.
- **A hardcoded supported list.** `is_supported_image` names the six accepted formats, so a Cargo feature change alone cannot widen the accepted set.
- **Policy as a validated value.** `ThumbnailPolicy` stores `NonZeroU32` and `NonZeroUsize`, so rendering cannot receive a zero edge or zero budget.
- **Errors as values.** `Error` is a `Copy` struct built only through crate-private constructors, so callers cannot invent a code.

```mermaid
flowchart LR
    D1["MIME by content"] --> P1["stored type describes the bytes"]
    D3["quality before resolution"] --> P3["long edge kept when budget allows"]
    D4["no enlargement"] --> P4["no wasted bytes"]
    D5["orientation applied twice"] --> P5["metadata and thumbnail agree"]
    D6["bounded decode"] --> P6["small file cannot request unbounded memory"]
    D7["hand-written MP4 reader"] --> P7["no video decoder dependency"]
```

## Errors

| Code | Kind | Cause |
| --- | --- | --- |
| `media.format.unsupported` | `UserActionRequired` | Bytes are not a supported image or video; an image format is recognized but not in the supported list; `render_thumbnail` receives non-image bytes. |
| `media.video.unsupported` | `UserActionRequired` | A video MIME other than MP4 or QuickTime, or an unknown MP4 brand. |
| `media.image.corrupt` | `Integrity` | Header dimensions unreadable, zero dimensions, or undecodable image data. |
| `media.video.corrupt` | `Integrity` | Malformed box sizes, missing `ftyp`, `moov`, `mvhd`, video `trak` or `tkhd`, zero timescale, unsupported header version, or zero dimensions. |
| `media.source.too_large` | `UserActionRequired` | An edge above 65 535 or more than 100 000 000 pixels in an image, a video or a frame. |
| `media.policy.edge_out_of_range` | `UserActionRequired` | Policy edge of 0 or above 4 096. |
| `media.policy.budget_out_of_range` | `UserActionRequired` | Policy budget below 1 024 or above 8 192 bytes. |
| `media.frame.dimensions_invalid` | `UserActionRequired` | Zero frame dimension or an area that overflows. |
| `media.frame.length_mismatch` | `UserActionRequired` | Frame pixels are not exactly `width * height * 3` bytes. |
| `media.thumbnail.encode_failed` | `Bug` | The JPEG encoder failed. |
| `media.thumbnail.budget_unreachable` | `Bug` | A 1x1 JPEG still exceeds the byte budget. |

```mermaid
flowchart TD
    E["media::Error"] --> U["UserActionRequired<br/>format.unsupported, video.unsupported,<br/>source.too_large, policy.*, frame.*"]
    E --> I["Integrity<br/>image.corrupt, video.corrupt"]
    E --> B["Bug<br/>thumbnail.encode_failed,<br/>thumbnail.budget_unreachable"]
```

`app` treats probe and thumbnail failures during upload as non-fatal: it keeps the file, stores whatever metadata was obtained, and falls back to `application/octet-stream` when `detect_mime` returns `None` (`crates/app/src/files/upload.rs`). If a caller propagates the error, `AppError::Media` forwards `code()` and `kind()` into `ErrorDto`, and `ui-nsh` shows the kind hint plus the code. `ErrorDetail` is read only by this crate's tests. See [Error model](../concepts/error-model.md).

## Configuration and features

`media` has no Cargo features. Its accepted formats come from the `image` features in `crates/media/Cargo.toml` plus the hardcoded list in `crates/media/src/probe.rs::is_supported_image`.

The one configuration key is `thumbnail.max_edge`, a `u32` with default 160 (`crates/support/src/config/mod.rs`). `app` passes it to `ThumbnailPolicy::from_config`, which accepts 1 to 4 096 and always uses the fixed byte budget. The config parser only checks that the value is a `u32` (`crates/app/src/config_file.rs`), so an out-of-range value is accepted at startup, then makes `from_config` fail; upload then skips thumbnails and keeps the probe metadata.

```mermaid
flowchart LR
    CFG["thumbnail.max_edge<br/>default 160"] --> FP["ThumbnailPolicy::from_config<br/>accepts 1..4096"]
    FP --> RT["render_thumbnail and<br/>render_frame_thumbnail"]
    IMGF["image Cargo features:<br/>png, jpeg, gif, webp, bmp, tiff"] --> LIST["is_supported_image<br/>hardcoded six"]
    LIST --> PM["probe and render accept"]
    BUDGET["fixed byte budget 1024..8192"] --> FP
```

| Constant | Value | Effect |
| --- | --- | --- |
| `MAX_SOURCE_PIXELS` | 100 000 000 | Pixel cap for images, video and frames. |
| `MAX_SOURCE_EDGE` | 65 535 | Per-edge cap for images, video and frames. |
| `MAX_DECODE_ALLOC_BYTES` | 268 435 456 | Decoder allocation cap (256 MiB). |
| `MAX_THUMBNAIL_EDGE` | 4 096 | Policy edge ceiling. |
| `MIN_THUMBNAIL_EDGE` | 1 | Exported floor; the policy enforces the lower bound through `NonZeroU32`. |
| `MIN_THUMBNAIL_BYTES` | 1 024 | Policy budget floor. |
| `MAX_THUMBNAIL_BYTES` | 8 192 | Policy budget ceiling; equals `types::THUMBNAIL_MAX_BYTES`, which also caps `inline_thumbnail`. |
| `JPEG_MIME_TYPE` | `image/jpeg` | MIME type returned by every `Thumbnail`. |

See [Configuration](../concepts/configuration.md).

## Testing

Run `cargo nextest run -p media`.

- `crates/media/src/unit_tests.rs` checks all 11 error codes against their kind and detail, the `Display` and `Debug` output, and the full accepted range of `ThumbnailPolicy`, including that the edge is checked before the budget.
- `crates/media/tests/common/mod.rs` loads fixtures and generates test input: patterned PNG and JPEG, JPEG with an injected EXIF orientation segment, RGBA PNG, and MP4 bytes assembled from `ftyp`, `mvhd`, `tkhd`, `hdlr`, `trak` and `moov` boxes.
- `tests/image_probe.rs` and `tests/video_probe.rs` cover every supported image format, all eight EXIF orientations, MP4 and QuickTime brands, version 0 and 1 headers, unknown duration, and the error codes.
- `tests/image_thumbnail.rs` and `tests/frame_thumbnail.rs` check the long edge, no enlargement, orientation, determinism, byte budgets, alpha compositing, and frame validation.
- `tests/corrupt_inputs.rs` covers empty, truncated and malformed inputs in both the probe and thumbnail paths.
- `tests/property.rs` feeds arbitrary bytes to all three entry points without panicking, and checks that thumbnails never exceed the long edge or byte budget and that policy construction is total.
- Fixtures: `tests/fixtures/landscape.png`, `orientation_6.jpg`, `oversized.png`.

```mermaid
flowchart TD
    T["cargo nextest run -p media"] --> U["unit_tests.rs<br/>11 error codes, policy range"]
    T --> C["tests/common/mod.rs<br/>fixtures and generated inputs"]
    C --> I["image_probe, video_probe"]
    C --> TH["image_thumbnail, frame_thumbnail"]
    C --> X["corrupt_inputs"]
    C --> P["property: arbitrary bytes, bounds"]
```

See [Testing approach](../concepts/testing.md).

## Gotchas

- `detect_mime` and `probe_media` can disagree. `detect_mime` accepts any `image/*` or `video/*` signature known to `infer`, while `probe_media` accepts six image formats and two video MIME types. A file can receive a MIME type and still fail probing.
- `app` probes only the first `transport.piece_size` bytes. An MP4 whose `moov` sits after that prefix fails with `media.video.corrupt`, and an image whose pixels extend past the prefix may probe but fail thumbnail rendering. Both failures are ignored on upload.
- Containers other than MP4 and QuickTime are rejected by `probe_media` even when `detect_mime` labels them as video. WebM is one example.
- A fragmented or streaming MP4 without a `moov` box is rejected; the probe requires the movie header up front.
- `duration_ms` is floored, and it is `None` for a zero duration or the all-ones sentinel. A valid video can therefore have no duration.
- `tkhd` dimensions have 16 fractional bits and are truncated, so 640.5 reports 640.
- The 1x1 budget error is classified as `Bug`; in normal use the JPEG quality ladder reaches the budget long before 1x1.
- `MIN_THUMBNAIL_EDGE` is exported but not used by `ThumbnailPolicy`.
- `ErrorDetail` and the `MAX_SOURCE_*` constants are not consumed outside this crate today.
- Input length is never capped. The limits bound decoded pixels and allocation, not the size of the byte slice.
- A probe can succeed while a thumbnail fails: dimensions live in the header, but `render_thumbnail` decodes every pixel.
- Thumbnails are never cached. Each call re-decodes and re-encodes.

```mermaid
flowchart LR
    A["detect_mime vs probe_media"] --> A1["MIME can exist and probing still fail"]
    B["app probes only piece_size bytes"] --> B1["late moov fails, ignored on upload"]
    C["tkhd 16.16 fixed point"] --> C1["640.5 reports 640"]
    D["duration floored"] --> D1["valid video can have no duration"]
    E["probe reads header, thumbnail decodes pixels"] --> E1["probe can succeed while thumbnail fails"]
```
