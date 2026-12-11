//! Единственный маппинг домен → proto/tonic: `ErrorKind → gRPC code`,
//! `ErrorInfo` кладётся в details, текст статуса — только стабильный `code`
//! (сырые исключения и URL наружу не уходят, design §6.3).

use prost::Message as _;
use tonic::{Code, Status};

use crate::error::{DomainError, ErrorKind};
use crate::operations::OperationSnapshotDomain;
use crate::ports::secret::SecretStoreStrength;
use crate::proto::{ErrorInfo as ErrorInfoProto, ErrorKind as ErrorKindProto, OperationSnapshot as OperationSnapshotProto, SecretStoreStrength as SecretStoreStrengthProto};

pub fn kind_to_proto(kind: ErrorKind) -> i32 {
    let proto = match kind {
        ErrorKind::Unspecified => ErrorKindProto::Unspecified,
        ErrorKind::InvalidInput => ErrorKindProto::InvalidInput,
        ErrorKind::Unauthorized => ErrorKindProto::Unauthorized,
        ErrorKind::Banned => ErrorKindProto::Banned,
        ErrorKind::NotFound => ErrorKindProto::NotFound,
        ErrorKind::Conflict => ErrorKindProto::Conflict,
        ErrorKind::IntegrityMismatch => ErrorKindProto::IntegrityMismatch,
        ErrorKind::DiskFull => ErrorKindProto::DiskFull,
        ErrorKind::PermissionDenied => ErrorKindProto::PermissionDenied,
        ErrorKind::NetworkTransient => ErrorKindProto::NetworkTransient,
        ErrorKind::NetworkPermanent => ErrorKindProto::NetworkPermanent,
        ErrorKind::RateLimited => ErrorKindProto::RateLimited,
        ErrorKind::UnsupportedLoader => ErrorKindProto::UnsupportedLoader,
        ErrorKind::CorruptState => ErrorKindProto::CorruptState,
        ErrorKind::Cancelled => ErrorKindProto::Cancelled,
        ErrorKind::Busy => ErrorKindProto::Busy,
        ErrorKind::CoreDegradedSecretStore => ErrorKindProto::CoreDegradedSecretStore,
        ErrorKind::OfflineStaleCache => ErrorKindProto::OfflineStaleCache,
    };
    proto as i32
}

pub fn proto_kind_to_domain(value: i32) -> ErrorKind {
    match value {
        x if x == ErrorKindProto::InvalidInput as i32 => ErrorKind::InvalidInput,
        x if x == ErrorKindProto::Unauthorized as i32 => ErrorKind::Unauthorized,
        x if x == ErrorKindProto::Banned as i32 => ErrorKind::Banned,
        x if x == ErrorKindProto::NotFound as i32 => ErrorKind::NotFound,
        x if x == ErrorKindProto::Conflict as i32 => ErrorKind::Conflict,
        x if x == ErrorKindProto::IntegrityMismatch as i32 => ErrorKind::IntegrityMismatch,
        x if x == ErrorKindProto::DiskFull as i32 => ErrorKind::DiskFull,
        x if x == ErrorKindProto::PermissionDenied as i32 => ErrorKind::PermissionDenied,
        x if x == ErrorKindProto::NetworkTransient as i32 => ErrorKind::NetworkTransient,
        x if x == ErrorKindProto::NetworkPermanent as i32 => ErrorKind::NetworkPermanent,
        x if x == ErrorKindProto::RateLimited as i32 => ErrorKind::RateLimited,
        x if x == ErrorKindProto::UnsupportedLoader as i32 => ErrorKind::UnsupportedLoader,
        x if x == ErrorKindProto::CorruptState as i32 => ErrorKind::CorruptState,
        x if x == ErrorKindProto::Cancelled as i32 => ErrorKind::Cancelled,
        x if x == ErrorKindProto::Busy as i32 => ErrorKind::Busy,
        x if x == ErrorKindProto::CoreDegradedSecretStore as i32 => {
            ErrorKind::CoreDegradedSecretStore
        }
        x if x == ErrorKindProto::OfflineStaleCache as i32 => ErrorKind::OfflineStaleCache,
        _ => ErrorKind::Unspecified,
    }
}

pub fn strength_to_proto(strength: SecretStoreStrength) -> i32 {
    let proto = match strength {
        SecretStoreStrength::Strong => SecretStoreStrengthProto::Strong,
        SecretStoreStrength::DegradedFile => SecretStoreStrengthProto::DegradedFile,
        SecretStoreStrength::Unavailable => SecretStoreStrengthProto::Unavailable,
    };
    proto as i32
}

pub fn to_proto(err: &DomainError) -> ErrorInfoProto {
    ErrorInfoProto {
        kind: kind_to_proto(err.kind),
        code: err.code.to_string(),
        phase: err.phase.clone(),
        retryable: err.retryable,
        operation_id: err.operation_id.clone(),
        debug_ref: err.debug_ref.clone(),
    }
}

pub fn snapshot_to_proto(snapshot: &OperationSnapshotDomain) -> OperationSnapshotProto {
    OperationSnapshotProto {
        operation_id: snapshot.operation_id.clone(),
        state: snapshot.state.clone(),
        phase: snapshot.phase.clone(),
        progress: snapshot.progress,
        seq: snapshot.seq,
        error: snapshot.error.as_ref().map(to_proto),
        warnings: snapshot.warnings.clone(),
        downloaded_bytes: snapshot.downloaded_bytes,
        total_bytes: snapshot.total_bytes,
        eta_secs: snapshot.eta_secs,
        hint: snapshot.hint.clone(),
        challenge_id: snapshot.challenge_id.clone(),
    }
}

fn status_code(kind: ErrorKind) -> Code {
    match kind {
        ErrorKind::Unspecified => Code::Unknown,
        ErrorKind::InvalidInput => Code::InvalidArgument,
        ErrorKind::Unauthorized => Code::Unauthenticated,
        ErrorKind::Banned => Code::PermissionDenied,
        ErrorKind::NotFound => Code::NotFound,
        ErrorKind::Conflict => Code::AlreadyExists,
        ErrorKind::IntegrityMismatch => Code::FailedPrecondition,
        ErrorKind::DiskFull => Code::ResourceExhausted,
        ErrorKind::PermissionDenied => Code::PermissionDenied,
        ErrorKind::NetworkTransient => Code::Unavailable,
        ErrorKind::NetworkPermanent => Code::FailedPrecondition,
        ErrorKind::RateLimited => Code::ResourceExhausted,
        ErrorKind::UnsupportedLoader => Code::Unimplemented,
        ErrorKind::CorruptState => Code::DataLoss,
        ErrorKind::Cancelled => Code::Cancelled,
        ErrorKind::Busy => Code::FailedPrecondition,
        ErrorKind::CoreDegradedSecretStore => Code::Internal,
        ErrorKind::OfflineStaleCache => Code::FailedPrecondition,
    }
}

pub fn domain_to_status(err: DomainError) -> Status {
    let info = to_proto(&err);
    let details = bytes::Bytes::from(info.encode_to_vec());
    Status::with_details(status_code(err.kind), err.code.to_string(), details)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corrupt_state_maps_to_data_loss_with_error_info_details() {
        let err = DomainError::new(ErrorKind::CorruptState, "settings.corrupt", false)
            .with_phase("settings.load");
        let status = domain_to_status(err);
        assert_eq!(status.code(), Code::DataLoss);
        assert_eq!(status.message(), "settings.corrupt");
        let info = ErrorInfoProto::decode(status.details()).unwrap();
        assert_eq!(proto_kind_to_domain(info.kind), ErrorKind::CorruptState);
        assert_eq!(info.code, "settings.corrupt");
        assert_eq!(info.phase, "settings.load");
        assert!(!info.retryable);
    }
}
