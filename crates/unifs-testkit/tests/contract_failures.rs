#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

mod common;

use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use unifs_provider_api::{
    AuthHost, ByteRange, CancelFlag, ConnectedAccount, DownloadBody, Error, ListPage, ObjectInfo,
    PageRequest, ProviderFactory, ProviderFuture, ProviderId, ProviderObjectId, QuotaState,
    StorageProvider, UploadSession, UploadToken,
};
use unifs_support::Clock;
use unifs_testkit::{build_manual_clock, clock_advance, kind_of, Outcome, Token};
use unifs_types::ErrorKind;

#[derive(Clone, Copy, PartialEq)]
enum Quirk {
    AllErr,

    SendErr,

    FinishNoChecksum,

    StatTime,

    StatName,

    StatSize,

    UnsortedFind,

    EnsureDrift,

    EnsureSameId,

    CapabilitiesZero,

    FindFabricates,

    WrongRead,

    DeleteErr,

    ResumeErr,

    WrongOffset,

    ListErr,
}

fn perturbed() -> Error {
    Error::transient()
}

struct Wrapper {
    inner: Box<dyn StorageProvider>,
    quirk: Quirk,
    bodies_opened: AtomicU64,

    ensures: AtomicU64,
}

impl StorageProvider for Wrapper {
    fn capabilities(&self) -> Result<unifs_provider_api::Capabilities, Error> {
        if self.quirk == Quirk::AllErr {
            return Err(perturbed());
        }
        if self.quirk == Quirk::CapabilitiesZero {
            return Ok(unifs_provider_api::Capabilities {
                piece_alignment: 0,
                checksum_algorithm: unifs_types::ProviderChecksumAlg::Md5,
                range_reads: false,
            });
        }
        self.inner.capabilities()
    }

    fn account_info(&self) -> ProviderFuture<'_, unifs_provider_api::AccountInfo> {
        if self.quirk == Quirk::AllErr {
            return Box::pin(std::future::ready(Err(perturbed())));
        }
        self.inner.account_info()
    }

    fn ensure_location(
        &self,
        kind: unifs_provider_api::LocationKind,
    ) -> ProviderFuture<'_, ProviderObjectId> {
        if self.quirk == Quirk::AllErr {
            return Box::pin(std::future::ready(Err(perturbed())));
        }
        if matches!(self.quirk, Quirk::EnsureSameId | Quirk::EnsureDrift) {
            let ordinal = self.ensures.fetch_add(1, Ordering::SeqCst);
            let id = match self.quirk {
                Quirk::EnsureSameId => "m-same",

                Quirk::EnsureDrift if ordinal.is_multiple_of(2) => "m-drift-b",
                _ => "m-drift-a",
            };
            let id = ProviderObjectId::new(id.to_owned()).expect("a valid id");
            return Box::pin(std::future::ready(Ok(id)));
        }
        self.inner.ensure_location(kind)
    }

    fn begin_upload<'a>(
        &'a self,
        location_id: &'a ProviderObjectId,
        name: &'a unifs_provider_api::ObjectName,
        total_size: u64,
        mime: &'a unifs_provider_api::MimeType,
    ) -> ProviderFuture<'a, Box<dyn UploadSession>> {
        if self.quirk == Quirk::AllErr {
            return Box::pin(std::future::ready(Err(perturbed())));
        }
        let quirk = self.quirk;
        let inner = self.inner.begin_upload(location_id, name, total_size, mime);
        Box::pin(async move {
            let session = inner.await?;
            Ok(Box::new(Wrapper::session_of(quirk, session)) as Box<dyn UploadSession>)
        })
    }

    fn resume_upload(&self, token: &UploadToken) -> ProviderFuture<'_, Box<dyn UploadSession>> {
        if self.quirk == Quirk::AllErr || self.quirk == Quirk::ResumeErr {
            return Box::pin(std::future::ready(Err(perturbed())));
        }
        let quirk = self.quirk;
        let inner = self.inner.resume_upload(token);
        Box::pin(async move {
            let session = inner.await?;
            Ok(Box::new(Wrapper::session_of(quirk, session)) as Box<dyn UploadSession>)
        })
    }

    fn open_download(
        &self,
        object_id: &ProviderObjectId,
        range: Option<ByteRange>,
    ) -> ProviderFuture<'_, Box<dyn DownloadBody>> {
        if self.quirk == Quirk::AllErr {
            return Box::pin(std::future::ready(Err(perturbed())));
        }
        let inner = self.inner.open_download(object_id, range);
        let broken_ordinal = self.bodies_opened.load(Ordering::SeqCst) + 1;
        let broken = self.quirk == Quirk::WrongRead && broken_ordinal >= 2;
        self.bodies_opened.store(broken_ordinal, Ordering::SeqCst);
        Box::pin(async move {
            let body = inner.await?;
            Ok(Box::new(WrapperBody { inner: body, broken, read: Cell::new(false) })
                as Box<dyn DownloadBody>)
        })
    }

    fn stat(&self, object_id: &ProviderObjectId) -> ProviderFuture<'_, ObjectInfo> {
        if self.quirk == Quirk::AllErr {
            return Box::pin(std::future::ready(Err(perturbed())));
        }
        let quirk = self.quirk;
        let inner = self.inner.stat(object_id);
        Box::pin(async move {
            let mut info = inner.await?;
            match quirk {
                Quirk::StatTime => {
                    info.created_at.original_string = "1970-01-01T00:00:00Z".to_owned();
                }
                Quirk::StatName => info.name = b"other".to_vec(),
                Quirk::StatSize => info.size += 1,
                _ => {}
            }
            Ok(info)
        })
    }

    fn find_by_name(
        &self,
        location_id: &ProviderObjectId,
        name: &unifs_provider_api::ObjectName,
    ) -> ProviderFuture<'_, Vec<ObjectInfo>> {
        if self.quirk == Quirk::AllErr {
            return Box::pin(std::future::ready(Err(perturbed())));
        }
        if self.quirk == Quirk::FindFabricates {
            let fabricated = ObjectInfo {
                provider_object_id: b"fabricated".to_vec(),
                name: name.as_bytes().to_vec(),
                size: 0,
                created_at: unifs_types::ProviderTimestamp::from_provider_string(
                    "2026-01-01T00:00:00Z".to_owned(),
                ),
                modified_at: unifs_types::ProviderTimestamp::from_provider_string(
                    "2026-01-01T00:00:00Z".to_owned(),
                ),
                checksum: None,
            };
            return Box::pin(std::future::ready(Ok(vec![fabricated])));
        }
        let quirk = self.quirk;
        let inner = self.inner.find_by_name(location_id, name);
        Box::pin(async move {
            let mut found = inner.await?;
            if quirk == Quirk::UnsortedFind {
                found.reverse();
            }
            Ok(found)
        })
    }

    fn list_page<'a>(
        &'a self,
        location_id: &'a ProviderObjectId,
        request: &'a PageRequest,
        cancel: &'a CancelFlag,
    ) -> ProviderFuture<'a, ListPage> {
        if self.quirk == Quirk::AllErr || self.quirk == Quirk::ListErr {
            return Box::pin(std::future::ready(Err(perturbed())));
        }
        self.inner.list_page(location_id, request, cancel)
    }

    fn delete_object(&self, object_id: &ProviderObjectId) -> ProviderFuture<'_, ()> {
        if self.quirk == Quirk::AllErr || self.quirk == Quirk::DeleteErr {
            return Box::pin(std::future::ready(Err(perturbed())));
        }
        self.inner.delete_object(object_id)
    }

    fn revoke(&self) -> ProviderFuture<'_, ()> {
        self.inner.revoke()
    }
}

impl Wrapper {
    fn session_of(quirk: Quirk, inner: Box<dyn UploadSession>) -> WrapperSession {
        WrapperSession { inner, quirk }
    }
}

struct WrapperSession {
    inner: Box<dyn UploadSession>,
    quirk: Quirk,
}

impl UploadSession for WrapperSession {
    fn token(&self) -> &UploadToken {
        self.inner.token()
    }

    fn confirmed_offset(&self) -> ProviderFuture<'_, u64> {
        if self.quirk == Quirk::WrongOffset {
            let inner = self.inner.confirmed_offset();
            return Box::pin(async move { Ok(inner.await? + 1) });
        }
        self.inner.confirmed_offset()
    }

    fn send_piece<'a>(
        &'a mut self,
        offset: u64,
        piece: &'a [u8],
        cancel: &'a CancelFlag,
    ) -> ProviderFuture<'a, u64> {
        if self.quirk == Quirk::SendErr {
            return Box::pin(std::future::ready(Err(perturbed())));
        }
        self.inner.send_piece(offset, piece, cancel)
    }

    fn finish(self: Box<Self>) -> ProviderFuture<'static, ObjectInfo> {
        if self.quirk == Quirk::FinishNoChecksum {
            return Box::pin(async move {
                let mut info = self.inner.finish().await?;
                info.checksum = None;
                Ok(info)
            });
        }
        self.inner.finish()
    }
}

struct WrapperBody {
    inner: Box<dyn DownloadBody>,
    broken: bool,
    read: Cell<bool>,
}

impl DownloadBody for WrapperBody {
    fn read_chunk<'a>(
        &'a mut self,
        max_len: u64,
        cancel: &'a CancelFlag,
    ) -> ProviderFuture<'a, Vec<u8>> {
        if cancel.is_cancelled() {
            return self.inner.read_chunk(max_len, cancel);
        }
        if self.broken {
            if self.read.replace(true) {
                return Box::pin(std::future::ready(Ok(Vec::new())));
            }
            return Box::pin(std::future::ready(Ok(b"unexpected".to_vec())));
        }
        self.inner.read_chunk(max_len, cancel)
    }
}

struct WrapperFactory {
    inner: Arc<unifs_provider_mock::MockFactory>,
    quirk: Quirk,
}

impl ProviderFactory for WrapperFactory {
    fn identify(&self) -> ProviderId {
        self.inner.identify()
    }

    fn authorize<'a>(&'a self, host: &'a dyn AuthHost) -> ProviderFuture<'a, ConnectedAccount> {
        self.inner.authorize(host)
    }

    fn restore(&self, credentials: &[u8]) -> Result<Box<dyn StorageProvider>, Error> {
        let inner = self.inner.restore(credentials)?;
        let bodies_opened = AtomicU64::new(0);
        Ok(Box::new(Wrapper {
            inner,
            quirk: self.quirk,
            bodies_opened,
            ensures: AtomicU64::new(0),
        }))
    }
}

fn run_with(quirk: Quirk) -> unifs_testkit::ContractReport {
    let (factory, _host, account) = common::connect(common::standard_quota());
    let input = unifs_testkit::ContractInput {
        factory: Arc::new(WrapperFactory { inner: factory, quirk }),
        provider: Box::new(Wrapper {
            inner: account.provider,
            quirk,
            bodies_opened: AtomicU64::new(0),
            ensures: AtomicU64::new(0),
        }),
        credentials: account.credentials.bytes().to_vec(),
        prefix: b"t".to_vec(),
        page_cap: 1_000,
    };
    common::run_contract(input)
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Op {
    EnsureLocation,
    BeginUpload,
    ResumeUpload,
    OpenDownload,
    Stat,
    FindByName,
    ListPage,
    DeleteObject,
    SendPiece,
    ConfirmedOffset,
    Finish,
    ReadChunk,
}

struct OpCounters {
    ensure_location: AtomicU64,
    begin_upload: AtomicU64,
    resume_upload: AtomicU64,
    open_download: AtomicU64,
    stat: AtomicU64,
    find_by_name: AtomicU64,
    list_page: AtomicU64,
    delete_object: AtomicU64,
    send_piece: AtomicU64,
    confirmed_offset: AtomicU64,
    finish: AtomicU64,
    read_chunk: AtomicU64,
}

impl Default for OpCounters {
    fn default() -> Self {
        Self {
            ensure_location: AtomicU64::new(0),
            begin_upload: AtomicU64::new(0),
            resume_upload: AtomicU64::new(0),
            open_download: AtomicU64::new(0),
            stat: AtomicU64::new(0),
            find_by_name: AtomicU64::new(0),
            list_page: AtomicU64::new(0),
            delete_object: AtomicU64::new(0),
            send_piece: AtomicU64::new(0),
            confirmed_offset: AtomicU64::new(0),
            finish: AtomicU64::new(0),
            read_chunk: AtomicU64::new(0),
        }
    }
}

#[derive(Clone, Copy)]
struct OpConfig {
    op: Op,
    from: u64,
}

impl OpConfig {
    fn fails(&self, op: Op, counters: &OpCounters) -> bool {
        let counter = match op {
            Op::EnsureLocation => &counters.ensure_location,
            Op::BeginUpload => &counters.begin_upload,
            Op::ResumeUpload => &counters.resume_upload,
            Op::OpenDownload => &counters.open_download,
            Op::ReadChunk => &counters.read_chunk,
            Op::Stat => &counters.stat,
            Op::FindByName => &counters.find_by_name,
            Op::ListPage => &counters.list_page,
            Op::DeleteObject => &counters.delete_object,
            Op::SendPiece => &counters.send_piece,
            Op::ConfirmedOffset => &counters.confirmed_offset,
            Op::Finish => &counters.finish,
        };
        let ordinal = counter.fetch_add(1, Ordering::SeqCst) + 1;
        self.op == op && ordinal >= self.from
    }
}

struct OpWrapper {
    inner: Box<dyn StorageProvider>,
    cfg: OpConfig,
    counters: Arc<OpCounters>,
}

impl StorageProvider for OpWrapper {
    fn capabilities(&self) -> Result<unifs_provider_api::Capabilities, Error> {
        self.inner.capabilities()
    }

    fn account_info(&self) -> ProviderFuture<'_, unifs_provider_api::AccountInfo> {
        self.inner.account_info()
    }

    fn ensure_location(
        &self,
        kind: unifs_provider_api::LocationKind,
    ) -> ProviderFuture<'_, ProviderObjectId> {
        if self.cfg.fails(Op::EnsureLocation, &self.counters) {
            return Box::pin(std::future::ready(Err(perturbed())));
        }
        self.inner.ensure_location(kind)
    }

    fn begin_upload<'a>(
        &'a self,
        location_id: &'a ProviderObjectId,
        name: &'a unifs_provider_api::ObjectName,
        total_size: u64,
        mime: &'a unifs_provider_api::MimeType,
    ) -> ProviderFuture<'a, Box<dyn UploadSession>> {
        if self.cfg.fails(Op::BeginUpload, &self.counters) {
            return Box::pin(std::future::ready(Err(perturbed())));
        }
        let cfg = self.cfg;
        let counters = Arc::clone(&self.counters);
        let inner = self.inner.begin_upload(location_id, name, total_size, mime);
        Box::pin(async move {
            let session = inner.await?;
            Ok(Box::new(OpSession { inner: session, cfg, counters }) as Box<dyn UploadSession>)
        })
    }

    fn resume_upload(&self, token: &UploadToken) -> ProviderFuture<'_, Box<dyn UploadSession>> {
        if self.cfg.fails(Op::ResumeUpload, &self.counters) {
            return Box::pin(std::future::ready(Err(perturbed())));
        }
        let cfg = self.cfg;
        let counters = Arc::clone(&self.counters);
        let inner = self.inner.resume_upload(token);
        Box::pin(async move {
            let session = inner.await?;
            Ok(Box::new(OpSession { inner: session, cfg, counters }) as Box<dyn UploadSession>)
        })
    }

    fn open_download(
        &self,
        object_id: &ProviderObjectId,
        range: Option<ByteRange>,
    ) -> ProviderFuture<'_, Box<dyn DownloadBody>> {
        if self.cfg.fails(Op::OpenDownload, &self.counters) {
            return Box::pin(std::future::ready(Err(perturbed())));
        }
        let cfg = self.cfg;
        let counters = Arc::clone(&self.counters);
        let inner = self.inner.open_download(object_id, range);
        Box::pin(async move {
            let body = inner.await?;
            Ok(Box::new(OpBody { inner: body, cfg, counters }) as Box<dyn DownloadBody>)
        })
    }

    fn stat(&self, object_id: &ProviderObjectId) -> ProviderFuture<'_, ObjectInfo> {
        if self.cfg.fails(Op::Stat, &self.counters) {
            return Box::pin(std::future::ready(Err(perturbed())));
        }
        self.inner.stat(object_id)
    }

    fn find_by_name(
        &self,
        location_id: &ProviderObjectId,
        name: &unifs_provider_api::ObjectName,
    ) -> ProviderFuture<'_, Vec<ObjectInfo>> {
        if self.cfg.fails(Op::FindByName, &self.counters) {
            return Box::pin(std::future::ready(Err(perturbed())));
        }
        self.inner.find_by_name(location_id, name)
    }

    fn list_page<'a>(
        &'a self,
        location_id: &'a ProviderObjectId,
        request: &'a PageRequest,
        cancel: &'a CancelFlag,
    ) -> ProviderFuture<'a, ListPage> {
        if self.cfg.fails(Op::ListPage, &self.counters) {
            return Box::pin(std::future::ready(Err(perturbed())));
        }
        self.inner.list_page(location_id, request, cancel)
    }

    fn delete_object(&self, object_id: &ProviderObjectId) -> ProviderFuture<'_, ()> {
        if self.cfg.fails(Op::DeleteObject, &self.counters) {
            return Box::pin(std::future::ready(Err(perturbed())));
        }
        self.inner.delete_object(object_id)
    }

    fn revoke(&self) -> ProviderFuture<'_, ()> {
        self.inner.revoke()
    }
}

struct OpSession {
    inner: Box<dyn UploadSession>,
    cfg: OpConfig,
    counters: Arc<OpCounters>,
}

impl UploadSession for OpSession {
    fn token(&self) -> &UploadToken {
        self.inner.token()
    }

    fn confirmed_offset(&self) -> ProviderFuture<'_, u64> {
        if self.cfg.fails(Op::ConfirmedOffset, &self.counters) {
            return Box::pin(std::future::ready(Err(perturbed())));
        }
        self.inner.confirmed_offset()
    }

    fn send_piece<'a>(
        &'a mut self,
        offset: u64,
        piece: &'a [u8],
        cancel: &'a CancelFlag,
    ) -> ProviderFuture<'a, u64> {
        if self.cfg.fails(Op::SendPiece, &self.counters) {
            return Box::pin(std::future::ready(Err(perturbed())));
        }
        self.inner.send_piece(offset, piece, cancel)
    }

    fn finish(self: Box<Self>) -> ProviderFuture<'static, ObjectInfo> {
        if self.cfg.fails(Op::Finish, &self.counters) {
            return Box::pin(std::future::ready(Err(perturbed())));
        }
        self.inner.finish()
    }
}

struct OpBody {
    inner: Box<dyn DownloadBody>,
    cfg: OpConfig,
    counters: Arc<OpCounters>,
}

impl DownloadBody for OpBody {
    fn read_chunk<'a>(
        &'a mut self,
        max_len: u64,
        cancel: &'a CancelFlag,
    ) -> ProviderFuture<'a, Vec<u8>> {
        if self.cfg.fails(Op::ReadChunk, &self.counters) {
            return Box::pin(std::future::ready(Err(perturbed())));
        }
        self.inner.read_chunk(max_len, cancel)
    }
}

fn run_failing(op: Op, from: u64) -> unifs_testkit::ContractReport {
    let (factory, _host, account) = common::connect(common::standard_quota());

    let counters = Arc::new(OpCounters::default());
    let cfg = OpConfig { op, from };
    let input = unifs_testkit::ContractInput {
        factory: Arc::new(OpFactory { inner: factory, cfg, counters: Arc::clone(&counters) }),
        provider: Box::new(OpWrapper { inner: account.provider, cfg, counters }),
        credentials: account.credentials.bytes().to_vec(),
        prefix: b"t".to_vec(),
        page_cap: 1_000,
    };
    common::run_contract(input)
}

struct OpFactory {
    inner: Arc<unifs_provider_mock::MockFactory>,
    cfg: OpConfig,
    counters: Arc<OpCounters>,
}

impl ProviderFactory for OpFactory {
    fn identify(&self) -> ProviderId {
        self.inner.identify()
    }

    fn authorize<'a>(&'a self, host: &'a dyn AuthHost) -> ProviderFuture<'a, ConnectedAccount> {
        self.inner.authorize(host)
    }

    fn restore(&self, credentials: &[u8]) -> Result<Box<dyn StorageProvider>, Error> {
        let inner = self.inner.restore(credentials)?;
        Ok(Box::new(OpWrapper { inner, cfg: self.cfg, counters: Arc::clone(&self.counters) }))
    }
}

fn assert_failed(report: &unifs_testkit::ContractReport, case: &str, detail: &str) {
    let row = report
        .rows
        .iter()
        .find(|row| row.case == case)
        .unwrap_or_else(|| panic!("case {case} is in the report"));
    assert_eq!(row.outcome, Outcome::Failed, "case {case}: {row:?}");
    assert_eq!(row.detail, detail, "case {case}: {row:?}");
}

#[test]
fn a_provider_that_fails_every_operation_reports_code_rows() {
    let report = run_with(Quirk::AllErr);
    for case in ["capabilities", "account_info", "ensure_data", "ensure_vault", "ensure_recovery"] {
        assert_failed(&report, case, "code");
        let row = report.rows.iter().find(|row| row.case == case).unwrap();
        assert_eq!(row.expected, Token::Ok);
        assert_eq!(row.actual, Token::Code("provider.transient"));
    }

    for case in ["download_missing", "stat_missing"] {
        assert_failed(&report, case, "code");
    }

    assert_failed(&report, "cleanup", "cleanup");

    assert_failed(&report, "upload_empty", "skipped_dependency");
    assert_failed(&report, "resume_partial", "skipped_dependency");
    assert_failed(&report, "find_duplicates", "skipped_dependency");
    assert_failed(&report, "cancel_list", "skipped_dependency");
}

#[test]
fn a_failing_send_reports_code_rows_across_the_upload_cases() {
    let report = run_with(Quirk::SendErr);
    for case in
        ["upload_short", "upload_hidden", "resume_partial", "finish_incomplete", "find_duplicates"]
    {
        assert_failed(&report, case, "code");
    }
}

#[test]
fn a_finish_without_a_checksum_reports_the_checksum_detail() {
    let report = run_with(Quirk::FinishNoChecksum);
    assert_failed(&report, "upload_empty", "checksum");
    let row = report.rows.iter().find(|row| row.case == "upload_empty").unwrap();
    assert_eq!(row.expected, Token::Equal);
    assert_eq!(row.actual, Token::Differ);
}

#[test]
fn a_stat_that_disagrees_with_finish_reports_time_name_and_size() {
    let report = run_with(Quirk::StatTime);
    assert_failed(&report, "upload_empty", "time");

    let report = run_with(Quirk::StatName);
    assert_failed(&report, "upload_empty", "name");

    let report = run_with(Quirk::StatSize);
    assert_failed(&report, "upload_empty", "size");
}

#[test]
fn unsorted_find_results_report_the_order_detail() {
    let report = run_with(Quirk::UnsortedFind);

    assert_failed(&report, "find_duplicates", "order");

    assert_failed(&report, "delete_one", "skipped_dependency");

    let row = report.rows.iter().find(|row| row.case == "cleanup").unwrap();
    assert_eq!(row.outcome, Outcome::Passed, "{row:?}");
}

#[test]
fn wrong_reads_report_bytes_failures_after_the_short_upload() {
    let report = run_with(Quirk::WrongRead);

    let row = report.rows.iter().find(|row| row.case == "upload_short").unwrap();
    assert_eq!(row.outcome, Outcome::Passed, "{row:?}");
    assert_failed(&report, "download_full", "bytes");
    assert_failed(&report, "download_range", "bytes");
    assert_failed(&report, "delete_one", "bytes");
    assert_failed(&report, "cancel_read", "bytes");
}

#[test]
fn a_failing_delete_reports_code_and_cleanup_details() {
    let report = run_with(Quirk::DeleteErr);
    assert_failed(&report, "delete_one", "code");

    assert_failed(&report, "delete_missing", "skipped_dependency");
    assert_failed(&report, "cleanup", "cleanup");
}

#[test]
fn a_failing_resume_reports_code_rows() {
    let report = run_with(Quirk::ResumeErr);
    assert_failed(&report, "resume_partial", "code");
    assert_failed(&report, "finish_incomplete", "code");
}

#[test]
fn a_wrong_confirmed_offset_reports_value_failures() {
    let report = run_with(Quirk::WrongOffset);
    assert_failed(&report, "resume_partial", "bytes");
    assert_failed(&report, "resume_bad_offset", "context");
    assert_failed(&report, "cancel_send", "code");
}

#[test]
fn a_failing_list_reports_code_rows() {
    let report = run_with(Quirk::ListErr);
    assert_failed(&report, "list_pages", "code");
    assert_failed(&report, "cancel_list", "code");
}

#[test]
fn the_clock_debug_renders_the_count_and_overflow_is_rejected() {
    let clock = build_manual_clock(0).expect("zero is accepted");
    assert_eq!(format!("{clock:?}"), "ManualClock(0)");

    let max = build_manual_clock(32_503_680_000_000).expect("the maximum is accepted");
    clock_advance(&max, i64::MAX).expect_err("the addition wraps");
    assert_eq!(max.now().expect("unchanged").unix_ms, 32_503_680_000_000);
}

#[test]
fn every_testkit_error_maps_to_the_bug_kind() {
    assert_eq!(kind_of(&unifs_testkit::Error::Pending), ErrorKind::Bug);
    assert_eq!(kind_of(&unifs_testkit::Error::InputPrefix), ErrorKind::Bug);
    assert_eq!(kind_of(&unifs_testkit::Error::InputPageCap { page_cap: 0 }), ErrorKind::Bug);
}

#[test]
fn the_standard_quota_shape_is_finite() {
    assert!(matches!(common::standard_quota(), QuotaState::Finite { .. }));
}

#[test]
fn drifting_ensure_ids_report_an_id_failure() {
    let report = run_with(Quirk::EnsureDrift);
    assert_failed(&report, "ensure_data", "id");
    let row = report.rows.iter().find(|row| row.case == "ensure_data").unwrap();
    assert_eq!(row.expected, Token::Equal);
    assert_eq!(row.actual, Token::Differ);

    assert_failed(&report, "ensure_vault", "id");
    assert_failed(&report, "ensure_recovery", "id");
    assert_failed(&report, "upload_empty", "skipped_dependency");
}

#[test]
fn an_ensure_matching_another_kind_reports_an_id_failure() {
    let report = run_with(Quirk::EnsureSameId);

    let row = report.rows.iter().find(|row| row.case == "ensure_data").unwrap();
    assert_eq!(row.outcome, Outcome::Passed, "{row:?}");
    assert_failed(&report, "ensure_vault", "id");
    assert_failed(&report, "ensure_recovery", "id");
}

#[test]
fn an_alignment_of_zero_reports_the_capabilities_code() {
    let report = run_with(Quirk::CapabilitiesZero);
    assert_failed(&report, "capabilities", "code");
    let row = report.rows.iter().find(|row| row.case == "capabilities").unwrap();
    assert_eq!(row.actual, Token::Code("provider.capabilities.alignment"));
}

#[test]
fn a_fabricated_find_result_reports_hidden_missing_id_and_cleanup() {
    let report = run_with(Quirk::FindFabricates);
    assert_failed(&report, "upload_empty", "hidden");
    assert_failed(&report, "upload_hidden", "hidden");
    assert_failed(&report, "resume_bad_offset", "context");
    assert_failed(&report, "list_pages", "missing_id");
    assert_failed(&report, "cancel_send", "hidden");
    assert_failed(&report, "cleanup", "cleanup");
}

#[test]
fn one_failing_operation_reports_code_rows_where_its_case_runs() {
    let cases: &[(Op, u64, &str, &str, &str)] = &[
        (Op::EnsureLocation, 1, "identify", "ensure_data", "code"),
        (Op::BeginUpload, 1, "identify", "upload_empty", "code"),
        (Op::BeginUpload, 2, "upload_empty", "upload_short", "code"),
        (Op::SendPiece, 1, "identify", "upload_short", "code"),
        (Op::SendPiece, 2, "upload_short", "upload_hidden", "code"),
        (Op::SendPiece, 6, "upload_short", "finish_incomplete", "code"),
        (Op::Finish, 1, "identify", "upload_empty", "code"),
        (Op::Finish, 2, "upload_empty", "upload_short", "code"),
        (Op::Stat, 1, "identify", "upload_empty", "code"),
        (Op::Stat, 2, "upload_empty", "upload_short", "code"),
        (Op::ResumeUpload, 2, "upload_empty", "resume_partial", "code"),
        (Op::ConfirmedOffset, 1, "identify", "resume_partial", "code"),
        (Op::ConfirmedOffset, 2, "upload_empty", "resume_partial", "code"),
        (Op::OpenDownload, 2, "upload_short", "download_full", "code"),
        (Op::ReadChunk, 3, "upload_short", "download_full", "code"),
        (Op::FindByName, 1, "identify", "upload_empty", "code"),
        (Op::FindByName, 3, "upload_empty", "find_duplicates", "code"),
        (Op::ListPage, 1, "identify", "list_pages", "code"),
        (Op::ListPage, 2, "upload_empty", "list_pages", "code"),
        (Op::DeleteObject, 1, "identify", "delete_one", "code"),
        (Op::DeleteObject, 2, "delete_one", "delete_missing", "code"),
    ];
    for (op, from, healthy, target, detail) in cases {
        let report = run_failing(*op, *from);
        let passed = report
            .rows
            .iter()
            .find(|row| row.case == *healthy)
            .unwrap_or_else(|| panic!("case {healthy} is in the report"));
        assert_eq!(passed.outcome, Outcome::Passed, "{op:?} from {from}: {passed:?}");
        assert_failed(&report, target, detail);
        let row = report.rows.iter().find(|row| row.case == *target).unwrap();
        assert_eq!(row.actual, Token::Code("provider.transient"), "{op:?} from {from}: {row:?}");
    }
}
