# unifs-media

Crate specification for media metadata extraction and thumbnail generation. Companion to technical-spec.md sections 3.1, 3.3, 4.1, 4.3, 4.4, 4.5, 7.5, 10.2, 14 and 16 item 6. Implements blueprint.md sections 3.7, 3.8, 7.1 and 18.

---

## 1. Purpose and boundaries

### 1.1 What this crate does

- Sniffs the MIME type of media bytes by content, without a file name or extension.
- Extracts image media properties: pixel width and height after EXIF orientation.
- Extracts video media properties from ISO base media files: presentation width and height, and duration in milliseconds.
- Generates a low-resolution JPEG thumbnail from image bytes or from an already decoded RGB video frame.
- Applies EXIF orientation before downscaling so thumbnails match the displayed orientation.
- Honors the configured long-edge maximum from technical-spec.md 4.5 and the 8 KiB thumbnail cap of technical-spec.md 16 item 6 and specs/unifs-types.md 5.6.
- Downscales deterministically: the same input bytes and policy produce byte-identical thumbnails.
- Returns stable error kinds and codes for unsupported, corrupt, oversized, or mismatched input, and never panics on untrusted bytes.

### 1.2 What this crate must never do

- Perform filesystem, network, database, credential-store, browser, process, or OS clock access (technical-spec.md 4.1; AGENTS.md spec rules). Bytes and metadata enter as arguments; metadata and thumbnail bytes leave as return values.
- Spawn ffmpeg or any external process. Video decoding is an adapter concern; the composing crate supplies an already decoded RGB frame to the frame thumbnail path.
- Read configuration files or own configuration defaults. It receives the configured maximum edge and applies the fixed 8 KiB cap.
- Store thumbnails or metadata in the vault, choose vault operations, or write the database. Those belong to unifs-vault and unifs-db.
- Define envelope, container, compression, or vault formats (technical-spec.md 7, 8).
- Emit log events, or include source bytes, file names, or paths in an error.
- Depend on a concrete provider, the message bus, or any UI crate (technical-spec.md 3.2).
- Use `unsafe`, or `unwrap`, `expect`, or `panic` outside tests (technical-spec.md 4.1; AGENTS.md).

---

## 2. Place in the workspace

### 2.1 Dependencies

| Direction | Crate | What crosses the boundary |
| --- | --- | --- |
| Depends on (workspace) | `unifs-types` | `MediaMetadata`, `THUMBNAIL_MAX_BYTES`, and `ErrorKind` (technical-spec.md 3.1; specs/unifs-types.md 5.6, 5.7) |
| Depended on by | `unifs-storage` upload pipeline | Metadata extraction and thumbnail generation before encryption and placement (technical-spec.md 10.2 step 1) |
| Depended on by | `unifs-app` | Supplies decoded video frames and the configured thumbnail edge |
| Must not be depended on by | `unifs-ui-*` | UI isolation rule (technical-spec.md 3.2 rule 1) |

This crate is a leaf engine crate. It defines no traits for others to implement and has no adapters of its own.

### 2.2 Parent document sections

| Section | Role in this spec |
| --- | --- |
| blueprint.md 3.7, 3.8 | Unified view, metadata extraction, and low-resolution thumbnails |
| blueprint.md 7.1 | File record fields that consume MIME type, media metadata, and the thumbnail |
| blueprint.md 7.2, 15.2 | Thumbnails are vault metadata and never leave the encrypted vault |
| blueprint.md 18 | First-release requirements for thumbnails, metadata, and MIME type |
| technical-spec.md 3.1, 3.2 | Crate responsibility and dependency direction |
| technical-spec.md 3.3 | Approved media crates: `image`, `kamadak-exif`, `infer`; ffmpeg is external |
| technical-spec.md 4.1 | No direct outside-world access; pure decision logic |
| technical-spec.md 4.3, 4.4 | Stable error kinds; no secrets or source bytes in errors or logs |
| technical-spec.md 4.5 | `thumbnail.max_edge`, accepted range, and the 8 KiB budget |
| technical-spec.md 7.5 | Thumbnails are stored as plaintext metadata inside the encrypted vault container, not as file content |
| technical-spec.md 10.2 | Upload step 1 performs metadata extraction and thumbnail generation |
| technical-spec.md 14 | Unit, property, known-answer, and untrusted-input layers |
| technical-spec.md 16 item 6 | Inline thumbnails, long edge and 8 KiB cap |

Out of scope here: preview rendering, full-resolution decoding for display, audio metadata, subtitle tracks, video playback, thumbnail caching, and vault persistence.

---

## 3. Vocabulary

| Term | Meaning |
| --- | --- |
| Media bytes | An in-memory byte slice supplied by the caller; treated as untrusted. |
| MIME type | A static IANA media type string derived from content sniffing, never from a file name. |
| Image probe | MIME type, kind, oriented pixel dimensions, and absent duration for a still image. |
| Video probe | MIME type, kind, presentation dimensions, and duration for an ISO base media video. |
| EXIF orientation | The TIFF/EXIF orientation value 1 through 8 that describes how stored pixels must be transformed for display. |
| Oriented dimensions | Pixel width and height after applying EXIF orientation; orientation values 5 through 8 exchange width and height. |
| Thumbnail policy | Caller-supplied maximum long edge in pixels plus the maximum encoded byte budget. |
| Long edge | The larger of thumbnail width and height. |
| Deterministic downscaling | Integer target-size computation and a fixed filter and quality ladder, producing identical bytes for identical input. |
| RGB frame | Caller-decoded video frame as tightly packed 8-bit red, green, blue triples in row-major order. |
| ISO base media file | MP4, M4V, or QuickTime container with `ftyp` and `moov` boxes. |
| Presentation dimensions | The video track width and height recorded in the track header, in whole pixels. |
| Stable error | A media error with an immutable code string and exactly one kind from technical-spec.md 4.3. |
| Source pixel limit | Fixed safety bound on decoded image area; exceeding it is a stable error, not an allocation attempt. |

---

## 4. Public contract

All operations are pure functions and accessors. They read only their arguments and allocate only their results. Errors are `media::Error` mapped per section 7. No operation touches the clock, the filesystem, the network, or global state.

### 4.1 Thumbnail policy

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| from_config | Configured maximum edge in pixels | Thumbnail policy | Edge is inside the accepted range of technical-spec.md 4.5 | Byte budget equals the 8 KiB cap from unifs-types | media.policy.edge_out_of_range |
| new | Maximum edge in pixels, maximum encoded bytes | Thumbnail policy | Edge 1 to 4096 inclusive; bytes 1024 to 8192 inclusive | Both values are retained and exposed by accessors | media.policy.edge_out_of_range, media.policy.budget_out_of_range |
| max_edge | Policy reference | Maximum long edge | Policy exists | Equals the value accepted at construction | none |
| max_bytes | Policy reference | Maximum encoded size | Policy exists | Equals the value accepted at construction, never above 8192 | none |

The crate never invents an edge default. `from_config` exists so the composing crate passes `thumbnail.max_edge` from configuration and the budget stays tied to the vault type.

### 4.2 MIME detection

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| detect_mime | Media bytes | Optional static MIME type | None | Returns a type only for recognized image or video content; unrecognized bytes and non-media content return absent | none |

Detection inspects magic bytes only and never decodes pixel or frame data. A caller that needs properties uses the probe operations.

### 4.3 Metadata probes

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| probe_media | Media bytes | Media probe: kind, MIME type, MediaMetadata | None | Image dimensions are oriented; video duration is whole milliseconds; absent properties stay absent | media.format.unsupported, media.video.unsupported, media.image.corrupt, media.video.corrupt, media.source.too_large |
| kind | Probe reference | Image or video | Probe exists | Matches the container family that was probed | none |
| mime_type | Probe reference | Static MIME type | Probe exists | One of the supported image or video types of section 5 | none |
| metadata | Probe reference | Reference to MediaMetadata | Probe exists | Fields populated per section 5; no field is invented | none |

Image probing reads the header and dimensions and does not allocate the full pixel buffer. Video probing parses box headers only. Both accept arbitrary bytes up to caller-supplied length.

### 4.4 Thumbnails

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| render_thumbnail | Image bytes, policy reference | Thumbnail | None | Output is JPEG; long edge at most policy maximum unless the source is smaller; encoded size at most policy budget; EXIF orientation applied; deterministic | media.format.unsupported, media.image.corrupt, media.source.too_large, media.thumbnail.encode_failed, media.thumbnail.budget_unreachable |
| render_frame_thumbnail | RGB frame, policy reference | Thumbnail | Frame dimensions positive; frame length equals width times height times three; source area within the source pixel limit | Output is JPEG; long edge and byte budget honored; no orientation transform because a decoded frame is already display-oriented; deterministic | media.frame.dimensions_invalid, media.frame.length_mismatch, media.source.too_large, media.thumbnail.encode_failed, media.thumbnail.budget_unreachable |
| RgbFrame::new | Width, height, pixel slice | RGB frame or error | Width and height are positive; pixel length equals width times height times three | The view borrows the supplied slice without copying | media.frame.dimensions_invalid, media.frame.length_mismatch |
| bytes | Thumbnail reference | JPEG bytes | Thumbnail exists | Non-empty and at most the policy budget; MIME type is image/jpeg | none |
| width, height | Thumbnail reference | Pixel dimensions | Thumbnail exists | Dimensions match the encoded JPEG and the long edge is at most the policy maximum | none |

A thumbnail is always JPEG so that one container and one decoder path serve every supported source. Alpha is composited over white before encoding. Animated image sources contribute their first frame. A video thumbnail never decodes the video: the caller passes a frame decoded outside this crate.

### 4.5 Source safety bounds

| Bound | Value | Consequence |
| --- | --- | --- |
| Source pixel limit | 100,000,000 pixels | media.source.too_large before full decode |
| Decode allocation limit | 256 MiB | media.image.corrupt |
| Header dimension limit | 65,535 pixels per side | media.image.corrupt |
| Minimum encoded thumbnail edge | 1 pixel | Never exceeded during budget reduction |
| JPEG quality ladder | 85, 75, 65, 55, 45, 35 | Tried in order at each target size |
| Budget reduction step | Three quarters, rounded down, minimum one pixel | Repeated until the budget fits or an edge reaches one pixel |

The first three bounds are fixed safety limits, not user configuration. The quality ladder and reduction step are deterministic algorithm constants. The configured long edge and the byte budget are the only policy inputs.

### 4.6 Determinism

- Target dimensions use integer rounding: scaled side equals the source side times the maximum edge, plus half the long edge, divided by the long edge, with a minimum of one.
- Resizing uses the triangle filter of the image crate at the computed target size.
- JPEG encoding uses the fixed quality ladder and no metadata segments.
- No timestamp, random value, locale, environment variable, or hash-map iteration order influences output.
- Property tests assert byte equality across repeated calls with equal inputs.

---

## 5. Supported media

### 5.1 Images

| MIME type | Container | Metadata source | Thumbnail source |
| --- | --- | --- | --- |
| image/png | PNG | Header dimensions | Full decode |
| image/jpeg | JPEG | Header dimensions plus EXIF orientation | Full decode |
| image/gif | GIF | First-frame dimensions | First frame |
| image/webp | WebP | Header dimensions | First frame |
| image/bmp | BMP | Header dimensions | Full decode |
| image/tiff | TIFF | Header dimensions plus EXIF orientation | First frame |

Animated GIF and WebP use the first frame for both dimensions and thumbnail. Other image formats return media.format.unsupported even when a generic sniffer recognizes them, because this crate has no decoder for them. Dimension values are reported after EXIF orientation; orientation values outside 1 through 8, missing EXIF, and malformed EXIF are treated as no transform rather than as a decode failure.

### 5.2 Video

| MIME type | Container | Metadata extracted |
| --- | --- | --- |
| video/mp4 | ISO base media, MP4 and M4V brands | Duration from the movie header; presentation dimensions from the video track header |
| video/quicktime | ISO base media, QuickTime brand | Same as MP4 |

Other video containers, including WebM, Matroska, AVI, and MPEG transport streams, return media.video.unsupported. The crate does not parse their metadata and does not generate their thumbnails.

Duration is the movie-header duration divided by its timescale and truncated to whole milliseconds. An absent, zero, or all-ones unknown duration is reported as absent. Presentation dimensions are the track-header values rounded down from 16.16 fixed point. The track transformation matrix is not applied, so a rotated phone video reports the stored presentation size; the caller's frame decoder supplies the display-oriented frame and this crate does not rotate it again.

### 5.3 Sniffing

- Image recognition agrees with the image crate's format guess for the six supported formats.
- Video recognition accepts an ISO base media file whose first box is `ftyp` and whose brand identifies MP4, M4V, or QuickTime.
- Non-media content and random bytes are not classified.
- A recognized container whose payload cannot be parsed returns the corrupt code for its family, never a panic.

---

## 6. Behavior

### 6.1 Probe order

1. Read the content type from magic bytes.
2. Route images to the image probe and ISO base media video to the video probe.
3. Return media.format.unsupported for unrecognized content and media.video.unsupported for a recognized but unsupported video container.
4. Validate dimensions against the source safety bounds before any full decode.

### 6.2 Thumbnail order

1. Decode the source image, or accept the caller's RGB frame.
2. Apply EXIF orientation for image bytes.
3. Compute the target size so the long edge is at most the policy maximum and the aspect ratio is preserved.
4. Flatten any alpha over white.
5. Encode JPEG at each quality in the ladder and stop at the first result inside the byte budget.
6. If no quality fits, reduce both target sides by the reduction step, with a floor of one pixel, and repeat.
7. Return media.thumbnail.budget_unreachable only if the one-pixel result still exceeds the budget; this is not expected for any accepted policy.
8. Return media.thumbnail.encode_failed if the encoder itself reports failure.

An image already smaller than the policy maximum is not enlarged. A zero-sized decoded image is corrupt. A frame with zero width or height is rejected at construction.

### 6.3 Error stability

- Codes, kinds, and detail values are append-only. An existing code never changes meaning.
- Errors carry only the code, kind, and a detail enum value. They never carry source bytes, file names, paths, dimensions of untrusted input, or provider text.
- `Debug` of an error prints the code only, matching the error display.
- No operation retries internally. Retry policy belongs to unifs-support and its consumer.

### 6.4 Concurrency

All public values are owned, immutable, and `Send` and `Sync`. No interior mutability and no global cache exist. Operations may run concurrently on separate inputs.

### 6.5 Crash points

This crate has no persistent state. A process interruption loses only the in-flight computation. No crash point exists.

---

## 7. Errors

### 7.1 Error type

One `thiserror` enum-or-struct error type for the crate. Each value carries:

- An immutable static code string.
- Exactly one `unifs_types::ErrorKind`.
- A detail enum value naming the failed step.

### 7.2 Catalog

| Code | Kind | Situation |
| --- | --- | --- |
| media.format.unsupported | UserActionRequired | Content is not a supported image or video format |
| media.video.unsupported | UserActionRequired | Content is video in a container this crate does not parse |
| media.image.corrupt | Integrity | A supported image header or payload cannot be decoded |
| media.video.corrupt | Integrity | A supported video container has malformed or missing boxes |
| media.source.too_large | UserActionRequired | Declared or supplied dimensions exceed the source pixel limit |
| media.policy.edge_out_of_range | UserActionRequired | Configured maximum edge is outside 1 to 4096 |
| media.policy.budget_out_of_range | UserActionRequired | Byte budget is outside 1024 to 8192 |
| media.frame.dimensions_invalid | UserActionRequired | Frame width or height is zero or the area overflows |
| media.frame.length_mismatch | UserActionRequired | Frame byte length is not exactly width times height times three |
| media.thumbnail.encode_failed | Bug | The JPEG encoder rejected a validly sized image |
| media.thumbnail.budget_unreachable | Bug | Even a one-pixel thumbnail exceeded the byte budget |

### 7.3 Mapping rules

- Unsupported content is a user-action kind because re-uploading or converting the source is a user decision, not a retryable transport event.
- Corrupt payloads are integrity failures, consistent with technical-spec.md 4.3.
- Invalid policy values are user-action errors, matching the configuration mapping in specs/unifs-support.md.
- Encoder and impossible-budget failures are bug kinds because they indicate a defect in this crate, not in the input.

---

## 8. Configuration

| Parameter | Owner | How this crate receives it |
| --- | --- | --- |
| thumbnail.max_edge | unifs-support AppConfig; loaded by unifs-app | Argument to policy construction |
| Thumbnail byte cap 8192 | unifs-types constant and technical-spec.md 16 item 6 | Read from unifs-types by from_config |
| Accepted edge range 1 to 4096 | unifs-support accepted range | Enforced by policy construction |
| Source pixel limit, allocation limit, JPEG ladder, reduction step | This crate | Fixed algorithm and safety constants of section 4.5 |

The crate contains no defaults file, no environment lookup, and no feature flag that changes policy. Tests construct policies explicitly.

---

## 9. Security and privacy

| Concern | Rule |
| --- | --- |
| Thumbnail plaintext | Thumbnails are metadata and are stored only inside the encrypted vault; this crate returns bytes to the caller and performs no storage |
| File contents | Never logged, never placed in an error, never retained after the call returns |
| File names and paths | This crate receives neither; content sniffing never needs them |
| Untrusted input | Every parser is bounds-checked; malformed lengths, truncated boxes, zero timescales, and oversized dimensions return stable errors |
| Decompression bombs | Source pixel, per-side, and allocation limits are enforced before full decode |
| Allocation overflow | Width times height and channel-count arithmetic use checked multiplication |
| Panics | No indexing without bounds checks, no slicing with unchecked ranges, no integer division by an unchecked zero |
| Determinism | No clock, randomness, or environment input exists |

The caller is responsible for encrypting the returned thumbnail into the vault and for wiping source buffers when its own policy requires it.

---

## 10. External crates

| Crate | Role in unifs-media | Kind |
| --- | --- | --- |
| image | Decode supported images, apply orientation transforms, resize, encode JPEG, read header dimensions | runtime |
| kamadak-exif | Read the EXIF orientation of JPEG and TIFF containers | runtime |
| infer | Content sniffing of image and video magic bytes | runtime |
| thiserror | Error type | runtime |
| unifs-types | MediaMetadata, thumbnail byte cap, ErrorKind | workspace runtime |
| proptest | Arbitrary-byte and budget properties | dev only |

serde, mime_guess, and ffmpeg are not used. No other dependency is added without the approval rule in AGENTS.md. The image crate is configured with only the six supported format features.

---

## 11. Test plan

Ordered micro-features for TDD. Each ends with the crate checks of section 13 and is committed separately.

| Order | Name | Spec section | Layer | Key cases |
| --- | --- | --- | --- | --- |
| 1 | crate_spec | all | documentation | Spec exists before code and matches blueprint and technical-spec |
| 2 | error_catalog_and_policy | 4.1, 7 | unit | Every code maps to one kind; edge and budget bounds accept and reject the boundary values; from_config uses the vault cap |
| 3 | mime_and_image_probe | 4.2, 4.3, 5.1 | unit, known-answer | PNG, JPEG, GIF, WebP, BMP, TIFF recognized; unsupported bytes absent or unsupported; EXIF orientation 1 through 8 swaps dimensions where required |
| 4 | image_thumbnail | 4.4, 4.6, 6.2 | unit, known-answer | Long edge honored, no enlargement, orientation applied, alpha flattened, repeated calls byte-identical, budget met at a reduced quality, 8 KiB cap honored for a noisy source |
| 5 | frame_thumbnail | 4.4, 6.2 | unit | Exact RGB length accepted, short and long frames rejected, zero dimensions rejected, budget and long edge honored |
| 6 | video_probe | 4.3, 5.2 | unit, known-answer | MP4 and QuickTime MIME, duration and presentation dimensions; version 0 and version 1 headers; unknown duration absent; malformed box sizes corrupt; unsupported video container rejected |
| 7 | no_panic_and_property | 4.5, 6.3 | property | Arbitrary bytes never panic in detect, probe, or thumbnail; thumbnail dimensions and byte budget are invariants; policy boundaries hold |
| 8 | corrupt_inputs | 6, 7 | unit | Truncated images, truncated videos, zero timescale, and oversized dimensions return the mapped code and kind |

Coverage floor: at least 85 percent line coverage for the crate, with every error constructor and every public operation exercised.

---

## 12. Fixtures

| Asset | Location | Purpose |
| --- | --- | --- |
| landscape.png | crates/unifs-media/tests/fixtures/ | Small 32 by 16 image with distinct regions for orientation and dimension checks |
| orientation_6.jpg | crates/unifs-media/tests/fixtures/ | Small JPEG carrying EXIF orientation 6; stored 40 by 20, displayed 20 by 40 |
| oversized.png | crates/unifs-media/tests/fixtures/ | Valid PNG header declaring 100,000 by 100,000 pixels for the source pixel limit path |
| mp4 metadata builders | crates/unifs-media/tests/common/ | Generated ISO base media boxes for duration, dimensions, version 0 and version 1 headers, and malformed lengths |
| RGB frame builders | crates/unifs-media/tests/common/ | Deterministic gradient and noise frames for budget and determinism checks |
| truncated and random bytes | generated in tests | Corrupt and unsupported input boundaries |

Binary fixtures are small, committed, and never regenerated silently. Generated fixtures are deterministic functions of their arguments.

---

## 13. Done criteria

- The public operations of section 4 are implemented and exported from the library root.
- Image and video metadata use `unifs_types::MediaMetadata`; no duplicate metadata type is introduced.
- Thumbnail output honors the configured long edge, the policy byte budget, and the 8 KiB vault cap.
- EXIF orientation values 1 through 8 are applied before downscaling.
- Unsupported, corrupt, oversized, and mismatched inputs return the catalogued codes and kinds without panicking.
- No comments, rustdoc, or specification citations exist in code, fixtures, configuration, or scripts.
- No `unsafe`; no `unwrap`, `expect`, or `panic` outside tests; no weakened tests.
- `cargo fmt --all`, `cargo clippy -p unifs-media --all-targets` with warnings denied, `cargo nextest run -p unifs-media --all-targets`, the dependency-rules script, and `cargo deny check` pass.
- All micro-features of section 11 are complete, committed one per micro-feature, and no micro-feature is batched with another.

---

## 14. Decision log

| Topic | Decision | Basis |
| --- | --- | --- |
| Crate responsibility | Leaf pure crate: bytes and metadata in, metadata and thumbnail bytes out | technical-spec.md 3.1 |
| Workspace dependency | unifs-types only | technical-spec.md 3.1 |
| Video decoding | Outside the crate; caller supplies a decoded RGB frame | technical-spec.md 4.1 and 3.3 external ffmpeg |
| Video metadata scope | ISO base media MP4, M4V, and QuickTime only | Approved crates contain no broader video parser |
| Unsupported video | Stable user-action error rather than best-effort metadata | Blueprint 3.8 requires media properties; partial results would be ambiguous |
| Image formats | Six formats the image crate decodes with selected features | technical-spec.md 3.3 |
| MIME source | Content sniffing with infer and image format detection | Blueprint 3.8; no file-name dependency |
| EXIF dependency | kamadak-exif for orientation; invalid EXIF treated as no transform | Approved crate; robustness on real camera files |
| Thumbnail format | JPEG at a fixed quality ladder | One decoder path, small size, no alpha ambiguity |
| Alpha handling | Composite over white | Deterministic and matches typical preview background |
| Orientation order | Apply EXIF before resizing | Thumbnail orientation must match displayed image |
| Long-edge policy | Caller supplies configured edge; crate applies 1 to 4096 range | technical-spec.md 4.5; no hard-coded default logic |
| Byte budget | Fixed 8192 cap from unifs-types, optionally lower for tests and callers | technical-spec.md 16 item 6; specs/unifs-types.md 5.6 |
| Determinism | Integer target sizing, triangle filter, fixed quality ladder | Property-testable requirement |
| Source safety bounds | 100 million pixels, 256 MiB allocation, 65,535 per side | Prevent decompression bombs on untrusted bytes |
| Error kinds | Unsupported and policy errors are user-action; corrupt is integrity; encoder and impossible budget are bug | technical-spec.md 4.3 and support config mapping |
| Video rotation | tkhd matrix not applied; frame caller provides display-oriented pixels | Keeps the parser small and the behavior explicit |
| Duration rounding | Truncate to whole milliseconds | Deterministic and matches integer metadata |
| Test fixtures | Two small binary fixtures plus deterministic generated media | Reproducible without large assets |
| Commit policy | One commit per validated micro-feature | AGENTS.md autonomous delivery policy and this run's instructions |
