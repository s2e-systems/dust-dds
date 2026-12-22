// DDS Security Table 9 – EntityId values for secure builtin data writers and data readers

use crate::transport::types::{
    BUILT_IN_READER_NO_KEY, BUILT_IN_READER_WITH_KEY, BUILT_IN_WRITER_NO_KEY,
    BUILT_IN_WRITER_WITH_KEY, EntityId,
};

/// EntityId for the `SEDPbuiltinPublicationsSecureWriter` (DDS Security Table 9, Section 7.4.7.1).
pub const ENTITYID_SEDP_BUILTIN_PUBLICATIONS_SECURE_WRITER: EntityId =
    EntityId::new([0xff, 0x00, 0x03], BUILT_IN_WRITER_WITH_KEY);

/// EntityId for the `SEDPbuiltinPublicationsSecureReader` (DDS Security Table 9, Section 7.4.7.1).
pub const ENTITYID_SEDP_BUILTIN_PUBLICATIONS_SECURE_READER: EntityId =
    EntityId::new([0xff, 0x00, 0x03], BUILT_IN_READER_WITH_KEY);

/// EntityId for the `SEDPbuiltinSubscriptionsSecureWriter` (DDS Security Table 9, Section 7.4.7.1).
pub const ENTITYID_SEDP_BUILTIN_SUBSCRIPTIONS_SECURE_WRITER: EntityId =
    EntityId::new([0xff, 0x00, 0x04], BUILT_IN_WRITER_WITH_KEY);

/// EntityId for the `SEDPbuiltinSubscriptionsSecureReader` (DDS Security Table 9, Section 7.4.7.1).
pub const ENTITYID_SEDP_BUILTIN_SUBSCRIPTIONS_SECURE_READER: EntityId =
    EntityId::new([0xff, 0x00, 0x04], BUILT_IN_READER_WITH_KEY);

/// EntityId for the `BuiltinParticipantMessageSecureWriter` (DDS Security Table 9, Section 7.4.7.1).
pub const ENTITYID_P2P_BUILTIN_PARTICIPANT_MESSAGE_SECURE_WRITER: EntityId =
    EntityId::new([0xff, 0x02, 0x00], BUILT_IN_WRITER_WITH_KEY);

/// EntityId for the `BuiltinParticipantMessageSecureReader` (DDS Security Table 9, Section 7.4.7.1).
pub const ENTITYID_P2P_BUILTIN_PARTICIPANT_MESSAGE_SECURE_READER: EntityId =
    EntityId::new([0xff, 0x02, 0x00], BUILT_IN_READER_WITH_KEY);

/// EntityId for the `BuiltinParticipantStatelessMessageWriter` (DDS Security Table 9, Section 7.4.7.1).
pub const ENTITYID_P2P_BUILTIN_PARTICIPANT_STATELESS_WRITER: EntityId =
    EntityId::new([0x00, 0x02, 0x01], BUILT_IN_WRITER_NO_KEY);

/// EntityId for the `BuiltinParticipantStatelessMessageReader` (DDS Security Table 9, Section 7.4.7.1).
pub const ENTITYID_P2P_BUILTIN_PARTICIPANT_STATELESS_READER: EntityId =
    EntityId::new([0x00, 0x02, 0x01], BUILT_IN_READER_NO_KEY);

/// EntityId for the `BuiltinParticipantVolatileMessageSecureWriter` (DDS Security Table 9, Section 7.4.7.1).
pub const ENTITYID_P2P_BUILTIN_PARTICIPANT_VOLATILE_SECURE_WRITER: EntityId =
    EntityId::new([0xff, 0x02, 0x02], BUILT_IN_WRITER_NO_KEY);

/// EntityId for the `BuiltinParticipantVolatileMessageSecureReader` (DDS Security Table 9, Section 7.4.7.1).
pub const ENTITYID_P2P_BUILTIN_PARTICIPANT_VOLATILE_SECURE_READER: EntityId =
    EntityId::new([0xff, 0x02, 0x02], BUILT_IN_READER_NO_KEY);

/// EntityId for the `SPDPbuiltinParticipantsSecureWriter` (DDS Security Table 9, Section 7.4.7.1).
pub const ENTITYID_SPDP_RELIABLE_BUILTIN_PARTICIPANT_SECURE_WRITER: EntityId =
    EntityId::new([0xff, 0x01, 0x01], BUILT_IN_WRITER_WITH_KEY);

/// EntityId for the `SPDPbuiltinParticipantsSecureReader` (DDS Security Table 9, Section 7.4.7.1).
pub const ENTITYID_SPDP_RELIABLE_BUILTIN_PARTICIPANT_SECURE_READER: EntityId =
    EntityId::new([0xff, 0x01, 0x01], BUILT_IN_READER_WITH_KEY);

/// EntityId for the `TypeLookupServiceRequestSecureWriter` (DDS Security Table 9, Section 7.4.7.1).
pub const ENTITYID_TL_SVC_REQ_SECURE_WRITER: EntityId =
    EntityId::new([0xff, 0x03, 0x00], BUILT_IN_WRITER_NO_KEY);

/// EntityId for the `TypeLookupServiceRequestSecureReader` (DDS Security Table 9, Section 7.4.7.1).
pub const ENTITYID_TL_SVC_REQ_SECURE_READER: EntityId =
    EntityId::new([0xff, 0x03, 0x00], BUILT_IN_READER_NO_KEY);

/// EntityId for the `TypeLookupServiceReplySecureWriter` (DDS Security Table 9, Section 7.4.7.1).
pub const ENTITYID_TL_SVC_REPLY_SECURE_WRITER: EntityId =
    EntityId::new([0xff, 0x03, 0x01], BUILT_IN_WRITER_NO_KEY);

/// EntityId for the `TypeLookupServiceReplySecureReader` (DDS Security Table 9, Section 7.4.7.1).
pub const ENTITYID_TL_SVC_REPLY_SECURE_READER: EntityId =
    EntityId::new([0xff, 0x03, 0x01], BUILT_IN_READER_NO_KEY);

/// GenericMessageClassId for authentication request token messages (DDS Security 7.5.3.5).
pub const GMCLASSID_SECURITY_AUTH_REQUEST: &str = "dds.sec.auth_request";

/// GenericMessageClassId for authentication handshake messages (DDS Security 7.5.3.5).
pub const GMCLASSID_SECURITY_AUTH_HANDSHAKE: &str = "dds.sec.auth";

/// GenericMessageClassId for participant crypto tokens messages (DDS Security 7.5.4.5).
pub const GMCLASSID_SECURITY_PARTICIPANT_CRYPTO_TOKENS: &str = "dds.sec.participant_crypto_tokens";

/// GenericMessageClassId for datawriter crypto tokens messages (DDS Security 7.5.4.5).
pub const GMCLASSID_SECURITY_DATAWRITER_CRYPTO_TOKENS: &str = "dds.sec.datawriter_crypto_tokens";

/// GenericMessageClassId for datareader crypto tokens messages (DDS Security 7.5.4.5).
pub const GMCLASSID_SECURITY_DATAREADER_CRYPTO_TOKENS: &str = "dds.sec.datareader_crypto_tokens";
