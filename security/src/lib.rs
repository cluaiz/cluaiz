//! 🛡️ Cluaiz Security Subsystem (`security/`)
//! The `permission.json` schema and the CEP audit log file. Enforcement lives at each call site
//! (see README.md).

pub mod access_log;
pub mod alerts;
pub mod api_keys;
pub mod key_usage;
pub mod rate_limit;
pub mod permission_schema;
pub mod audit;

pub use permission_schema::{PermissionSchema, ApiAuth, ApiToken, has_unnamed_tokens, ExecPolicy, SlotConfig, ModelSelection, SecurityModeInfo, OS_SANDBOX_MODES, SECURITY_MODES, UNUSED_FIELDS, chat_security_mode};
pub use api_keys::{KeySources, KEY_PREFIX, hash_key, hint_of, parse_expiry, EXPIRY_DAYS};
