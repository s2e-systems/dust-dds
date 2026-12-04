use super::{
    parameter_id_values::{
        DEFAULT_EXPECTS_INLINE_QOS, PID_BUILTIN_ENDPOINT_QOS, PID_BUILTIN_ENDPOINT_SET,
        PID_DEFAULT_MULTICAST_LOCATOR, PID_DEFAULT_UNICAST_LOCATOR, PID_DOMAIN_ID, PID_DOMAIN_TAG,
        PID_EXPECTS_INLINE_QOS, PID_METATRAFFIC_MULTICAST_LOCATOR, PID_METATRAFFIC_UNICAST_LOCATOR,
        PID_PARTICIPANT_GUID, PID_PARTICIPANT_LEASE_DURATION,
        PID_PARTICIPANT_MANUAL_LIVELINESS_COUNT, PID_PROTOCOL_VERSION, PID_USER_DATA, PID_VENDORID,
    },
    rtps_data_representation::CdrResult,
};
use crate::{
    builtin_topics::{
        BuiltInTopicKey, ParticipantBuiltinTopicData, ParticipantBuiltinTopicDataSecure,
    },
    dcps::data_representation_builtin_endpoints::{
        parameter_id_values::{
            DEFAULT_DOMAIN_TAG, DEFAULT_PARTICIPANT_LEASE_DURATION,
            PID_AVAILABLE_BUILTIN_ENDPOINTS_EXT, PID_IDENTITY_STATUS_TOKEN, PID_IDENTITY_TOKEN,
            PID_PARTICIPANT_SECURITY_BUILTIN_EP_SYMMETRIC_CIPHER_ALGORITHM_INFO,
            PID_PARTICIPANT_SECURITY_DIGITAL_SIGNATURE_ALGORITHM_INFO,
            PID_PARTICIPANT_SECURITY_KEY_ESTABLISHMENT_ALGORITHM_INFO,
            PID_PARTICIPANT_SECURITY_PROTECTION_INFO, PID_PERMISSIONS_TOKEN, PID_PROPERTY_LIST,
        },
        rtps_data_representation::ParameterList,
        rtps_data_representation_serialization::ParameterListSerializer,
    },
    infrastructure::{
        domain::DomainId,
        instance::InstanceHandle,
        qos_policy::{PropertyQosPolicy, UserDataQosPolicy},
        time::Duration,
    },
    transport::types::{Guid, GuidPrefix, Locator, Long, ProtocolVersion, VendorId},
    xtypes::type_support::TypeSupport,
};
use alloc::{string::String, vec, vec::Vec};

pub type Count = Long;

#[derive(PartialEq, Eq, Debug, Clone, Copy, TypeSupport)]
#[dust_dds(extensibility = "final", nested)]
pub struct BuiltinEndpointSet(pub u32);

impl Default for BuiltinEndpointSet {
    fn default() -> Self {
        Self(
            Self::BUILTIN_ENDPOINT_PARTICIPANT_ANNOUNCER
                | Self::BUILTIN_ENDPOINT_PARTICIPANT_MESSAGE_DATA_READER
                | Self::BUILTIN_ENDPOINT_PARTICIPANT_MESSAGE_DATA_WRITER
                | Self::BUILTIN_ENDPOINT_PARTICIPANT_DETECTOR
                | Self::BUILTIN_ENDPOINT_PUBLICATIONS_ANNOUNCER
                | Self::BUILTIN_ENDPOINT_PUBLICATIONS_DETECTOR
                | Self::BUILTIN_ENDPOINT_SUBSCRIPTIONS_ANNOUNCER
                | Self::BUILTIN_ENDPOINT_SUBSCRIPTIONS_DETECTOR
                | Self::BUILTIN_ENDPOINT_TOPICS_ANNOUNCER
                | Self::BUILTIN_ENDPOINT_TOPICS_DETECTOR
                | Self::BUILTIN_ENDPOINT_TYPE_LOOKUP_SERVICE_REQUEST_DATA_WRITER
                | Self::BUILTIN_ENDPOINT_TYPE_LOOKUP_SERVICE_REQUEST_DATA_READER
                | Self::BUILTIN_ENDPOINT_TYPE_LOOKUP_SERVICE_REPLY_DATA_WRITER
                | Self::BUILTIN_ENDPOINT_TYPE_LOOKUP_SERVICE_REPLY_DATA_READER,
        )
    }
}

impl BuiltinEndpointSet {
    pub const BUILTIN_ENDPOINT_PARTICIPANT_ANNOUNCER: u32 = 1 << 0;
    pub const BUILTIN_ENDPOINT_PARTICIPANT_DETECTOR: u32 = 1 << 1;
    pub const BUILTIN_ENDPOINT_PUBLICATIONS_ANNOUNCER: u32 = 1 << 2;
    pub const BUILTIN_ENDPOINT_PUBLICATIONS_DETECTOR: u32 = 1 << 3;
    pub const BUILTIN_ENDPOINT_SUBSCRIPTIONS_ANNOUNCER: u32 = 1 << 4;
    pub const BUILTIN_ENDPOINT_SUBSCRIPTIONS_DETECTOR: u32 = 1 << 5;

    /*
    The following have been deprecated in version 2.4 of the
    specification. These bits should not be used by versions of the
    protocol equal to or newer than the deprecated version unless
    they are used with the same meaning as in versions prior to the
    deprecated version.
    @position(6) DISC_BUILTIN_ENDPOINT_PARTICIPANT_PROXY_ANNOUNCER,
    @position(7) DISC_BUILTIN_ENDPOINT_PARTICIPANT_PROXY_DETECTOR,
    @position(8) DISC_BUILTIN_ENDPOINT_PARTICIPANT_STATE_ANNOUNCER,
    @position(9) DISC_BUILTIN_ENDPOINT_PARTICIPANT_STATE_DETECTOR,
    */

    pub const BUILTIN_ENDPOINT_PARTICIPANT_MESSAGE_DATA_WRITER: u32 = 1 << 10;
    pub const BUILTIN_ENDPOINT_PARTICIPANT_MESSAGE_DATA_READER: u32 = 1 << 11;

    /*
    Bits 12-15 have been reserved by the DDS-Xtypes 1.2 Specification
    and future revisions thereof.
    */
    pub const BUILTIN_ENDPOINT_TYPE_LOOKUP_SERVICE_REQUEST_DATA_WRITER: u32 = 1 << 12;
    pub const BUILTIN_ENDPOINT_TYPE_LOOKUP_SERVICE_REQUEST_DATA_READER: u32 = 1 << 13;
    pub const BUILTIN_ENDPOINT_TYPE_LOOKUP_SERVICE_REPLY_DATA_WRITER: u32 = 1 << 14;
    pub const BUILTIN_ENDPOINT_TYPE_LOOKUP_SERVICE_REPLY_DATA_READER: u32 = 1 << 15;

    /*
    Bits 16-27 defined by the DDS-Security 1.1 Specification (Table 11)
    */
    #[allow(dead_code)]
    pub const SEDP_BUILTIN_PUBLICATIONS_SECURE_WRITER: u32 = 1 << 16;
    #[allow(dead_code)]
    pub const SEDP_BUILTIN_PUBLICATIONS_SECURE_READER: u32 = 1 << 17;
    #[allow(dead_code)]
    pub const SEDP_BUILTIN_SUBSCRIPTIONS_SECURE_WRITER: u32 = 1 << 18;
    #[allow(dead_code)]
    pub const SEDP_BUILTIN_SUBSCRIPTIONS_SECURE_READER: u32 = 1 << 19;
    #[allow(dead_code)]
    pub const BUILTIN_PARTICIPANT_MESSAGE_SECURE_WRITER: u32 = 1 << 20;
    #[allow(dead_code)]
    pub const BUILTIN_PARTICIPANT_MESSAGE_SECURE_READER: u32 = 1 << 21;
    #[allow(dead_code)]
    pub const BUILTIN_PARTICIPANT_STATELESS_MESSAGE_WRITER: u32 = 1 << 22;
    #[allow(dead_code)]
    pub const BUILTIN_PARTICIPANT_STATELESS_MESSAGE_READER: u32 = 1 << 23;
    #[allow(dead_code)]
    pub const BUILTIN_PARTICIPANT_VOLATILE_MESSAGE_SECURE_WRITER: u32 = 1 << 24;
    #[allow(dead_code)]
    pub const BUILTIN_PARTICIPANT_VOLATILE_MESSAGE_SECURE_READER: u32 = 1 << 25;
    pub const SPDP_BUILTIN_PARTICIPANT_SECURE_WRITER: u32 = 1 << 26;
    pub const SPDP_BUILTIN_PARTICIPANT_SECURE_READER: u32 = 1 << 27;

    #[allow(dead_code)]
    pub const BUILTIN_ENDPOINT_SEDP_PUBLICATIONS_SECURE_WRITER: u32 =
        Self::SEDP_BUILTIN_PUBLICATIONS_SECURE_WRITER;
    #[allow(dead_code)]
    pub const BUILTIN_ENDPOINT_SEDP_PUBLICATIONS_SECURE_READER: u32 =
        Self::SEDP_BUILTIN_PUBLICATIONS_SECURE_READER;
    #[allow(dead_code)]
    pub const BUILTIN_ENDPOINT_SEDP_SUBSCRIPTIONS_SECURE_WRITER: u32 =
        Self::SEDP_BUILTIN_SUBSCRIPTIONS_SECURE_WRITER;
    #[allow(dead_code)]
    pub const BUILTIN_ENDPOINT_SEDP_SUBSCRIPTIONS_SECURE_READER: u32 =
        Self::SEDP_BUILTIN_SUBSCRIPTIONS_SECURE_READER;
    #[allow(dead_code)]
    pub const BUILTIN_ENDPOINT_PARTICIPANT_MESSAGE_SECURE_WRITER: u32 =
        Self::BUILTIN_PARTICIPANT_MESSAGE_SECURE_WRITER;
    #[allow(dead_code)]
    pub const BUILTIN_ENDPOINT_PARTICIPANT_MESSAGE_SECURE_READER: u32 =
        Self::BUILTIN_PARTICIPANT_MESSAGE_SECURE_READER;
    #[allow(dead_code)]
    pub const BUILTIN_ENDPOINT_PARTICIPANT_STATELESS_MESSAGE_WRITER: u32 =
        Self::BUILTIN_PARTICIPANT_STATELESS_MESSAGE_WRITER;
    #[allow(dead_code)]
    pub const BUILTIN_ENDPOINT_PARTICIPANT_STATELESS_MESSAGE_READER: u32 =
        Self::BUILTIN_PARTICIPANT_STATELESS_MESSAGE_READER;
    #[allow(dead_code)]
    pub const BUILTIN_ENDPOINT_PARTICIPANT_VOLATILE_MESSAGE_SECURE_WRITER: u32 =
        Self::BUILTIN_PARTICIPANT_VOLATILE_MESSAGE_SECURE_WRITER;
    #[allow(dead_code)]
    pub const BUILTIN_ENDPOINT_PARTICIPANT_VOLATILE_MESSAGE_SECURE_READER: u32 =
        Self::BUILTIN_PARTICIPANT_VOLATILE_MESSAGE_SECURE_READER;
    #[allow(dead_code)]
    pub const BUILTIN_ENDPOINT_SPDP_PARTICIPANT_SECURE_WRITER: u32 =
        Self::SPDP_BUILTIN_PARTICIPANT_SECURE_WRITER;
    #[allow(dead_code)]
    pub const BUILTIN_ENDPOINT_SPDP_PARTICIPANT_SECURE_READER: u32 =
        Self::SPDP_BUILTIN_PARTICIPANT_SECURE_READER;

    pub const BUILTIN_ENDPOINT_TOPICS_ANNOUNCER: u32 = 1 << 28;
    pub const BUILTIN_ENDPOINT_TOPICS_DETECTOR: u32 = 1 << 29;

    #[allow(dead_code)]
    pub fn new(value: u32) -> Self {
        Self(value)
    }

    pub fn has(&self, endpoint: u32) -> bool {
        (self.0 & endpoint) == endpoint
    }
}

#[derive(PartialEq, Eq, Debug, Default, Clone, Copy, TypeSupport)]
#[dust_dds(extensibility = "final", nested)]
pub struct BuiltinEndpointQos(pub u32);

impl BuiltinEndpointQos {
    #[allow(dead_code)]
    pub const BEST_EFFORT_PARTICIPANT_MESSAGE_DATA_READER: u32 = 1 << 29;

    #[allow(dead_code)]
    pub fn new(value: u32) -> Self {
        Self(value)
    }

    #[allow(dead_code)]
    pub fn has(&self, endpoint: u32) -> bool {
        (self.0 & endpoint) == endpoint
    }
}

#[derive(Debug, PartialEq, Eq, Clone)]
pub struct ParticipantProxy {
    pub(crate) domain_id: Option<DomainId>,
    pub(crate) domain_tag: String,
    pub(crate) protocol_version: ProtocolVersion,
    pub(crate) guid_prefix: GuidPrefix,
    pub(crate) vendor_id: VendorId,
    pub(crate) expects_inline_qos: bool,
    pub(crate) metatraffic_unicast_locator_list: Vec<Locator>,
    pub(crate) metatraffic_multicast_locator_list: Vec<Locator>,
    pub(crate) default_unicast_locator_list: Vec<Locator>,
    pub(crate) default_multicast_locator_list: Vec<Locator>,
    pub(crate) available_builtin_endpoints: BuiltinEndpointSet,
    pub(crate) manual_liveliness_count: Count,
    pub(crate) builtin_endpoint_qos: BuiltinEndpointQos,
}

#[derive(Debug, PartialEq, Eq, Clone)]
pub struct SpdpDiscoveredParticipantData {
    pub(crate) dds_participant_data: ParticipantBuiltinTopicData,
    pub(crate) participant_proxy: ParticipantProxy,
    pub(crate) lease_duration: Duration,
    pub(crate) discovered_participant_list: Vec<InstanceHandle>,
}

#[derive(Debug, PartialEq, Eq, Clone)]
pub struct SpdpDiscoveredParticipantDataSecure {
    pub(crate) dds_participant_data: ParticipantBuiltinTopicDataSecure,
    pub(crate) participant_proxy: ParticipantProxy,
    pub(crate) lease_duration: Duration,
    pub(crate) discovered_participant_list: Vec<InstanceHandle>,
}

impl ParticipantBuiltinTopicData {
    fn write_parameters(self, pl: &mut ParameterListSerializer<'_>) {
        if self.user_data != Default::default() {
            pl.write_xcdr1_parameter(PID_USER_DATA, self.user_data);
        }
        if let Some(property) = self.property {
            if property != PropertyQosPolicy::default() {
                pl.write_xcdr1_parameter(PID_PROPERTY_LIST, property);
            }
        }

        pl.write_xcdr1_parameter(PID_PARTICIPANT_GUID, self.key);

        if let Some(identity_token) = self.identity_token {
            pl.write_xcdr1_parameter(PID_IDENTITY_TOKEN, identity_token);
        }
        if let Some(permissions_token) = self.permissions_token {
            pl.write_xcdr1_parameter(PID_PERMISSIONS_TOKEN, permissions_token);
        }
        if let Some(protection_info) = self.protection_info {
            pl.write_xcdr1_parameter(PID_PARTICIPANT_SECURITY_PROTECTION_INFO, protection_info);
        }
        if let Some(available_builtin_endpoints_ext) = self.available_builtin_endpoints_ext {
            pl.write_xcdr1_parameter(
                PID_AVAILABLE_BUILTIN_ENDPOINTS_EXT,
                available_builtin_endpoints_ext,
            );
        }
        if let Some(digital_signature) = self.digital_signature {
            pl.write_xcdr1_parameter(
                PID_PARTICIPANT_SECURITY_DIGITAL_SIGNATURE_ALGORITHM_INFO,
                digital_signature,
            );
        }
        if let Some(key_establishment) = self.key_establishment {
            pl.write_xcdr1_parameter(
                PID_PARTICIPANT_SECURITY_KEY_ESTABLISHMENT_ALGORITHM_INFO,
                key_establishment,
            );
        }
        if let Some(symmetric_cipher) = self.symmetric_cipher {
            pl.write_xcdr1_parameter(
                PID_PARTICIPANT_SECURITY_BUILTIN_EP_SYMMETRIC_CIPHER_ALGORITHM_INFO,
                symmetric_cipher,
            );
        }
    }

    fn read_parameters(pl: &ParameterList<'_>) -> CdrResult<Self> {
        Ok(Self {
            key: pl.get_non_optional_parameter_xdcr(PID_PARTICIPANT_GUID)?,
            user_data: pl
                .get_optional_parameter_xdcr(PID_USER_DATA, UserDataQosPolicy::default())?,
            identity_token: pl.get_optional_parameter_xdcr1(PID_IDENTITY_TOKEN)?,
            permissions_token: pl.get_optional_parameter_xdcr1(PID_PERMISSIONS_TOKEN)?,
            protection_info: pl
                .get_optional_parameter_xdcr1(PID_PARTICIPANT_SECURITY_PROTECTION_INFO)?,
            available_builtin_endpoints_ext: pl
                .get_optional_parameter_xdcr1(PID_AVAILABLE_BUILTIN_ENDPOINTS_EXT)?,
            digital_signature: pl.get_optional_parameter_xdcr1(
                PID_PARTICIPANT_SECURITY_DIGITAL_SIGNATURE_ALGORITHM_INFO,
            )?,
            key_establishment: pl.get_optional_parameter_xdcr1(
                PID_PARTICIPANT_SECURITY_KEY_ESTABLISHMENT_ALGORITHM_INFO,
            )?,
            symmetric_cipher: pl.get_optional_parameter_xdcr1(
                PID_PARTICIPANT_SECURITY_BUILTIN_EP_SYMMETRIC_CIPHER_ALGORITHM_INFO,
            )?,
            property: pl.get_optional_parameter_xdcr1(PID_PROPERTY_LIST)?,
        })
    }
}

impl ParticipantProxy {
    fn write_parameters(self, pl: &mut ParameterListSerializer<'_>) {
        if let Some(domain_id) = self.domain_id {
            pl.write_cdr_parameter(PID_DOMAIN_ID, domain_id);
        }
        if self.domain_tag != DEFAULT_DOMAIN_TAG {
            pl.write_cdr_parameter(PID_DOMAIN_TAG, self.domain_tag);
        }
        pl.write_cdr_parameter(PID_PROTOCOL_VERSION, self.protocol_version);
        // guid_prefix is skipped because it is sent as the key
        pl.write_cdr_parameter(PID_VENDORID, self.vendor_id);
        if self.expects_inline_qos {
            pl.write_cdr_parameter(PID_EXPECTS_INLINE_QOS, self.expects_inline_qos);
        }
        for value in self.metatraffic_unicast_locator_list {
            pl.write_cdr_parameter(PID_METATRAFFIC_UNICAST_LOCATOR, value);
        }
        for value in self.metatraffic_multicast_locator_list {
            pl.write_cdr_parameter(PID_METATRAFFIC_MULTICAST_LOCATOR, value);
        }
        for value in self.default_unicast_locator_list {
            pl.write_cdr_parameter(PID_DEFAULT_UNICAST_LOCATOR, value);
        }
        for value in self.default_multicast_locator_list {
            pl.write_cdr_parameter(PID_DEFAULT_MULTICAST_LOCATOR, value);
        }

        pl.write_cdr_parameter(PID_BUILTIN_ENDPOINT_SET, self.available_builtin_endpoints);
        if self.manual_liveliness_count != Count::default() {
            pl.write_cdr_parameter(
                PID_PARTICIPANT_MANUAL_LIVELINESS_COUNT,
                self.manual_liveliness_count,
            );
        }
        if self.builtin_endpoint_qos != BuiltinEndpointQos::default() {
            pl.write_cdr_parameter(PID_BUILTIN_ENDPOINT_QOS, self.builtin_endpoint_qos);
        }
    }

    fn read_parameters(pl: &ParameterList<'_>) -> CdrResult<Self> {
        Ok(Self {
            domain_id: pl.get_non_optional_parameter(PID_DOMAIN_ID).ok(),
            domain_tag: pl
                .get_optional_parameter(PID_DOMAIN_TAG, String::from(DEFAULT_DOMAIN_TAG))?,
            protocol_version: pl.get_non_optional_parameter(PID_PROTOCOL_VERSION)?,
            guid_prefix: Guid::from(
                pl.get_non_optional_parameter_xdcr::<BuiltInTopicKey>(PID_PARTICIPANT_GUID)?
                    .value,
            )
            .prefix(),
            vendor_id: pl.get_non_optional_parameter(PID_VENDORID)?,
            expects_inline_qos: pl
                .get_optional_parameter(PID_EXPECTS_INLINE_QOS, DEFAULT_EXPECTS_INLINE_QOS)?,
            metatraffic_unicast_locator_list: pl
                .get_locator_list(PID_METATRAFFIC_UNICAST_LOCATOR)?,
            metatraffic_multicast_locator_list: pl
                .get_locator_list(PID_METATRAFFIC_MULTICAST_LOCATOR)?,
            default_unicast_locator_list: pl.get_locator_list(PID_DEFAULT_UNICAST_LOCATOR)?,
            default_multicast_locator_list: pl.get_locator_list(PID_DEFAULT_MULTICAST_LOCATOR)?,
            available_builtin_endpoints: pl.get_non_optional_parameter(PID_BUILTIN_ENDPOINT_SET)?,
            manual_liveliness_count: pl.get_optional_parameter(
                PID_PARTICIPANT_MANUAL_LIVELINESS_COUNT,
                Count::default(),
            )?,
            builtin_endpoint_qos: pl
                .get_optional_parameter(PID_BUILTIN_ENDPOINT_QOS, BuiltinEndpointQos::default())?,
        })
    }
}

impl SpdpDiscoveredParticipantData {
    pub fn into_bytes(self) -> Vec<u8> {
        let mut buffer = Vec::new();
        let mut pl = ParameterListSerializer::new(&mut buffer);
        pl.write_header();
        self.dds_participant_data.write_parameters(&mut pl);
        self.participant_proxy.write_parameters(&mut pl);
        pl.write_cdr_parameter(PID_PARTICIPANT_LEASE_DURATION, self.lease_duration);
        pl.write_sentinel();
        buffer
    }

    pub fn from_bytes(bytes: &[u8]) -> CdrResult<Self> {
        let pl = ParameterList::new(bytes)?;
        let dds_participant_data = ParticipantBuiltinTopicData::read_parameters(&pl)?;
        let participant_proxy = ParticipantProxy::read_parameters(&pl)?;
        let lease_duration = pl.get_optional_parameter(
            PID_PARTICIPANT_LEASE_DURATION,
            DEFAULT_PARTICIPANT_LEASE_DURATION,
        )?;
        Ok(SpdpDiscoveredParticipantData {
            dds_participant_data,
            participant_proxy,
            lease_duration,
            discovered_participant_list: vec![],
        })
    }
}

impl SpdpDiscoveredParticipantDataSecure {
    pub fn into_bytes(self) -> Vec<u8> {
        let mut buffer = Vec::new();
        let mut pl = ParameterListSerializer::new(&mut buffer);
        pl.write_header();
        self.dds_participant_data.parent.write_parameters(&mut pl);
        if let Some(identity_status_token) = self.dds_participant_data.identity_status_token {
            pl.write_xcdr1_parameter(PID_IDENTITY_STATUS_TOKEN, identity_status_token);
        }
        self.participant_proxy.write_parameters(&mut pl);
        pl.write_cdr_parameter(PID_PARTICIPANT_LEASE_DURATION, self.lease_duration);
        pl.write_sentinel();
        buffer
    }

    pub fn from_bytes(bytes: &[u8]) -> CdrResult<Self> {
        let pl = ParameterList::new(bytes)?;
        let parent = ParticipantBuiltinTopicData::read_parameters(&pl)?;
        let participant_proxy = ParticipantProxy::read_parameters(&pl)?;
        let lease_duration = pl.get_optional_parameter(
            PID_PARTICIPANT_LEASE_DURATION,
            DEFAULT_PARTICIPANT_LEASE_DURATION,
        )?;
        let identity_status_token = pl.get_optional_parameter_xdcr1(PID_IDENTITY_STATUS_TOKEN)?;
        Ok(SpdpDiscoveredParticipantDataSecure {
            dds_participant_data: ParticipantBuiltinTopicDataSecure {
                parent,
                identity_status_token,
            },
            participant_proxy,
            lease_duration,
            discovered_participant_list: vec![],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        builtin_topics::BuiltInTopicKey,
        dcps::data_representation_builtin_endpoints::parameter_id_values::DEFAULT_PARTICIPANT_LEASE_DURATION,
        infrastructure::qos_policy::UserDataQosPolicy, rtps::types::PROTOCOLVERSION_2_4,
    };

    #[test]
    fn serialize_spdp_discovered_participant_data() {
        let locator1 = Locator::new(11, 12, [1; 16]);
        let locator2 = Locator::new(21, 22, [2; 16]);

        let result = SpdpDiscoveredParticipantData {
            dds_participant_data: ParticipantBuiltinTopicData {
                key: BuiltInTopicKey {
                    value: [8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 0, 0, 1, 0xc1],
                },
                user_data: UserDataQosPolicy {
                    value: vec![97, 53],
                },
                identity_token: None,
                permissions_token: None,
                protection_info: None,
                available_builtin_endpoints_ext: None,
                digital_signature: None,
                key_establishment: None,
                symmetric_cipher: None,
                property: None,
            },
            participant_proxy: ParticipantProxy {
                domain_id: Some(0),
                domain_tag: "ab".to_string(),
                protocol_version: ProtocolVersion::new(2, 4),
                guid_prefix: [8; 12],
                vendor_id: [73, 74],
                expects_inline_qos: true,
                metatraffic_unicast_locator_list: vec![locator1, locator2],
                metatraffic_multicast_locator_list: vec![locator1],
                default_unicast_locator_list: vec![locator1],
                default_multicast_locator_list: vec![locator1],
                available_builtin_endpoints: BuiltinEndpointSet::new(
                    BuiltinEndpointSet::BUILTIN_ENDPOINT_PARTICIPANT_DETECTOR,
                ),
                manual_liveliness_count: 2,
                builtin_endpoint_qos: BuiltinEndpointQos::new(
                    BuiltinEndpointQos::BEST_EFFORT_PARTICIPANT_MESSAGE_DATA_READER,
                ),
            },
            lease_duration: Duration::new(10, 11),
            discovered_participant_list: vec![],
        }
        .into_bytes();

        let expected = [
            0x00, 0x03, 0x00, 0x00, // PL_CDR_LE
            44, 0x00, 8, 0x00, // PID_USER_DATA, Length
            2, 0, 0, 0, // sequence length
            97, 53, 0, 0, // data, padding (2 bytes)
            0x50, 0x00, 16, 0x00, // PID_PARTICIPANT_GUID, Length
            8, 8, 8, 8, // GuidPrefix
            8, 8, 8, 8, // GuidPrefix
            8, 8, 8, 8, // GuidPrefix
            0, 0, 1, 0xc1, // EntityId
            15, 0x00, 0x04, 0x00, // PID_DOMAIN_ID, Length: 4
            0x00, 0x00, 0x00, 0x00, // DomainId
            0x14, 0x40, 0x08, 0x00, // PID_DOMAIN_TAG, Length: 8
            3, 0x00, 0x00, 0x00, // DomainTag: string length (incl. terminator)
            b'a', b'b', 0, 0x00, // DomainTag: string + padding (1 byte)
            21, 0x00, 4, 0x00, // PID_PROTOCOL_VERSION, Length
            0x02, 0x04, 0x00, 0x00, // ProtocolVersion
            22, 0x00, 4, 0x00, // PID_VENDORID
            73, 74, 0x00, 0x00, // VendorId
            0x43, 0x00, 0x04, 0x00, // PID_EXPECTS_INLINE_QOS, Length: 4,
            0x01, 0x00, 0x00, 0x00, // True
            50, 0x00, 24, 0x00, // PID_METATRAFFIC_UNICAST_LOCATOR
            11, 0x00, 0x00, 0x00, // Locator{kind
            12, 0x00, 0x00, 0x00, // port,
            0x01, 0x01, 0x01, 0x01, //
            0x01, 0x01, 0x01, 0x01, // address
            0x01, 0x01, 0x01, 0x01, //
            0x01, 0x01, 0x01, 0x01, // }
            50, 0x00, 24, 0x00, // PID_METATRAFFIC_UNICAST_LOCATOR
            21, 0x00, 0x00, 0x00, // Locator{kind
            22, 0x00, 0x00, 0x00, // port,
            0x02, 0x02, 0x02, 0x02, //
            0x02, 0x02, 0x02, 0x02, // address
            0x02, 0x02, 0x02, 0x02, //
            0x02, 0x02, 0x02, 0x02, // }
            51, 0x00, 24, 0x00, // PID_METATRAFFIC_MULTICAST_LOCATOR
            11, 0x00, 0x00, 0x00, // Locator{kind
            12, 0x00, 0x00, 0x00, // port,
            0x01, 0x01, 0x01, 0x01, //
            0x01, 0x01, 0x01, 0x01, // address
            0x01, 0x01, 0x01, 0x01, //
            0x01, 0x01, 0x01, 0x01, // }
            49, 0x00, 24, 0x00, // PID_DEFAULT_UNICAST_LOCATOR
            11, 0x00, 0x00, 0x00, // Locator{kind
            12, 0x00, 0x00, 0x00, // port,
            0x01, 0x01, 0x01, 0x01, //
            0x01, 0x01, 0x01, 0x01, // address
            0x01, 0x01, 0x01, 0x01, //
            0x01, 0x01, 0x01, 0x01, // }
            72, 0x00, 24, 0x00, // PID_DEFAULT_MULTICAST_LOCATOR
            11, 0x00, 0x00, 0x00, // Locator{kind
            12, 0x00, 0x00, 0x00, // port,
            0x01, 0x01, 0x01, 0x01, //
            0x01, 0x01, 0x01, 0x01, // address
            0x01, 0x01, 0x01, 0x01, //
            0x01, 0x01, 0x01, 0x01, // }
            88, 0x00, 4, 0x00, // PID_BUILTIN_ENDPOINT_SET
            0x02, 0x00, 0x00, 0x00, //
            52, 0x00, 4, 0x00, // PID_PARTICIPANT_MANUAL_LIVELINESS_COUNT
            0x02, 0x00, 0x00, 0x00, // Count
            119, 0x00, 4, 0x00, // PID_BUILTIN_ENDPOINT_QOS
            0x00, 0x00, 0x00, 0x20, //
            2, 0x00, 8, 0x00, // PID_PARTICIPANT_LEASE_DURATION
            10, 0x00, 0x00, 0x00, // Duration: seconds
            11, 0x00, 0x00, 0x00, // Duration: fraction
            0x01, 0x00, 0x00, 0x00, // PID_SENTINEL
        ];
        assert_eq!(result, expected.to_vec());
    }

    #[test]
    fn serialize_spdp_discovered_participant_data_all_default() {
        let data = SpdpDiscoveredParticipantData {
            dds_participant_data: ParticipantBuiltinTopicData {
                key: BuiltInTopicKey {
                    value: [8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 0, 0, 1, 0xc1],
                },
                user_data: UserDataQosPolicy::default(),
                identity_token: None,
                permissions_token: None,
                protection_info: None,
                available_builtin_endpoints_ext: None,
                digital_signature: None,
                key_establishment: None,
                symmetric_cipher: None,
                property: None,
            },
            participant_proxy: ParticipantProxy {
                domain_id: None,
                domain_tag: String::from(DEFAULT_DOMAIN_TAG),
                protocol_version: PROTOCOLVERSION_2_4,
                guid_prefix: GuidPrefix::default(),
                vendor_id: [73, 74],
                expects_inline_qos: DEFAULT_EXPECTS_INLINE_QOS,
                metatraffic_unicast_locator_list: Vec::new(),
                metatraffic_multicast_locator_list: Vec::new(),
                default_unicast_locator_list: Vec::new(),
                default_multicast_locator_list: Vec::new(),
                available_builtin_endpoints: BuiltinEndpointSet::new(
                    BuiltinEndpointSet::BUILTIN_ENDPOINT_PARTICIPANT_DETECTOR,
                ),
                manual_liveliness_count: 0,
                builtin_endpoint_qos: BuiltinEndpointQos::default(),
            },
            lease_duration: DEFAULT_PARTICIPANT_LEASE_DURATION,
            discovered_participant_list: Vec::new(),
        }
        .into_bytes();

        let expected = [
            0x00, 0x03, 0x00, 0x00, // PL_CDR_LE
            0x50, 0x00, 16, 0x00, // PID_PARTICIPANT_GUID, Length
            8, 8, 8, 8, // GuidPrefix
            8, 8, 8, 8, // GuidPrefix
            8, 8, 8, 8, // GuidPrefix
            0, 0, 1, 0xc1, // EntityId
            0x15, 0x00, 4, 0x00, // PID_PROTOCOL_VERSION, Length
            0x02, 0x04, 0x00, 0x00, // ProtocolVersion
            0x16, 0x00, 4, 0x00, // PID_VENDORID
            73, 74, 0x00, 0x00, // VendorId
            88, 0x00, 4, 0x00, // PID_BUILTIN_ENDPOINT_SET
            0x02, 0x00, 0x00, 0x00, //
            0x02, 0x00, 8, 0x00, // PID_PARTICIPANT_LEASE_DURATION
            100, 0x00, 0x00, 0x00, // Duration: seconds
            0, 0x00, 0x00, 0x00, // Duration: fraction
            0x01, 0x00, 0x00, 0x00, // PID_SENTINEL
        ];
        assert_eq!(data, expected.to_vec());
    }

    #[test]
    fn deserialize_spdp_discovered_participant_data() {
        let locator1 = Locator::new(11, 12, [1; 16]);
        let locator2 = Locator::new(21, 22, [2; 16]);

        let domain_id = 1;
        let domain_tag = "ab".to_string();
        let protocol_version = ProtocolVersion::new(2, 4);
        let guid_prefix = [8; 12];
        let vendor_id = [73, 74];
        let expects_inline_qos = true;
        let metatraffic_unicast_locator_list = vec![locator1, locator2];
        let metatraffic_multicast_locator_list = vec![locator1];
        let default_unicast_locator_list = vec![locator1];
        let default_multicast_locator_list = vec![locator1];
        let available_builtin_endpoints =
            BuiltinEndpointSet::new(BuiltinEndpointSet::BUILTIN_ENDPOINT_PARTICIPANT_DETECTOR);
        let manual_liveliness_count = 2;
        let builtin_endpoint_qos = BuiltinEndpointQos::new(
            BuiltinEndpointQos::BEST_EFFORT_PARTICIPANT_MESSAGE_DATA_READER,
        );
        let lease_duration = Duration::new(10, 11);

        let expected = SpdpDiscoveredParticipantData {
            dds_participant_data: ParticipantBuiltinTopicData {
                key: BuiltInTopicKey {
                    value: [8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 0, 0, 1, 0xc1],
                },
                user_data: UserDataQosPolicy { value: vec![] },
                identity_token: None,
                permissions_token: None,
                protection_info: None,
                available_builtin_endpoints_ext: None,
                digital_signature: None,
                key_establishment: None,
                symmetric_cipher: None,
                property: None,
            },
            participant_proxy: ParticipantProxy {
                domain_id: Some(domain_id),
                domain_tag,
                protocol_version,
                guid_prefix,
                vendor_id,
                expects_inline_qos,
                metatraffic_unicast_locator_list,
                metatraffic_multicast_locator_list,
                default_unicast_locator_list,
                default_multicast_locator_list,
                available_builtin_endpoints,
                manual_liveliness_count,
                builtin_endpoint_qos,
            },
            lease_duration,
            discovered_participant_list: vec![],
        };

        let data = [
            0x00, 0x03, 0x00, 0x00, // PL_CDR_LE
            15, 0x00, 4, 0, // PID_DOMAIN_ID, Length: 4
            0x01, 0x00, 0, 0x00, // DomainId
            0x14, 0x40, 0x08, 0x00, // PID_DOMAIN_TAG, Length: 8
            3, 0x00, 0x00, 0x00, // DomainTag: string length (incl. terminator)
            b'a', b'b', 0, 0x00, // DomainTag: string + padding (1 byte)
            21, 0x00, 4, 0x00, // PID_PROTOCOL_VERSION, Length
            0x02, 0x04, 0x00, 0x00, // ProtocolVersion
            80, 0x00, 16, 0x00, // PID_PARTICIPANT_GUID, Length
            8, 8, 8, 8, // GuidPrefix
            8, 8, 8, 8, // GuidPrefix
            8, 8, 8, 8, // GuidPrefix
            0, 0, 1, 0xc1, // EntityId,
            22, 0x00, 4, 0x00, // PID_VENDORID
            73, 74, 0x00, 0x00, // VendorId
            67, 0x00, 0x04, 0x00, // PID_EXPECTS_INLINE_QOS, Length: 4,
            0x01, 0x00, 0x00, 0x00, // True
            50, 0x00, 24, 0x00, // PID_METATRAFFIC_UNICAST_LOCATOR
            11, 0x00, 0x00, 0x00, // Locator{kind
            12, 0x00, 0x00, 0x00, // port,
            0x01, 0x01, 0x01, 0x01, //
            0x01, 0x01, 0x01, 0x01, // address
            0x01, 0x01, 0x01, 0x01, //
            0x01, 0x01, 0x01, 0x01, // }
            50, 0x00, 24, 0x00, // PID_METATRAFFIC_UNICAST_LOCATOR
            21, 0x00, 0x00, 0x00, // Locator{kind
            22, 0x00, 0x00, 0x00, // port,
            0x02, 0x02, 0x02, 0x02, //
            0x02, 0x02, 0x02, 0x02, // address
            0x02, 0x02, 0x02, 0x02, //
            0x02, 0x02, 0x02, 0x02, // }
            51, 0x00, 24, 0x00, // PID_METATRAFFIC_MULTICAST_LOCATOR
            11, 0x00, 0x00, 0x00, // Locator{kind
            12, 0x00, 0x00, 0x00, // port,
            0x01, 0x01, 0x01, 0x01, //
            0x01, 0x01, 0x01, 0x01, // address
            0x01, 0x01, 0x01, 0x01, //
            0x01, 0x01, 0x01, 0x01, // }
            49, 0x00, 24, 0x00, // PID_DEFAULT_UNICAST_LOCATOR
            11, 0x00, 0x00, 0x00, // Locator{kind
            12, 0x00, 0x00, 0x00, // port,
            0x01, 0x01, 0x01, 0x01, //
            0x01, 0x01, 0x01, 0x01, // address
            0x01, 0x01, 0x01, 0x01, //
            0x01, 0x01, 0x01, 0x01, // }
            72, 0x00, 24, 0x00, // PID_DEFAULT_MULTICAST_LOCATOR
            11, 0x00, 0x00, 0x00, // Locator{kind
            12, 0x00, 0x00, 0x00, // port,
            0x01, 0x01, 0x01, 0x01, //
            0x01, 0x01, 0x01, 0x01, // address
            0x01, 0x01, 0x01, 0x01, //
            0x01, 0x01, 0x01, 0x01, // }
            88, 0x00, 4, 0x00, // PID_BUILTIN_ENDPOINT_SET
            0x02, 0x00, 0x00, 0x00, //
            0x34, 0x00, 4, 0x00, // PID_PARTICIPANT_MANUAL_LIVELINESS_COUNT
            0x02, 0x00, 0x00, 0x00, // Count
            119, 0x00, 4, 0x00, // PID_BUILTIN_ENDPOINT_QOS
            0x00, 0x00, 0x00, 0x20, //
            2, 0x00, 8, 0x00, // PID_PARTICIPANT_LEASE_DURATION
            10, 0x00, 0x00, 0x00, // Duration: seconds
            11, 0x00, 0x00, 0x00, // Duration: fraction
            0x01, 0x00, 0x00, 0x00, // PID_SENTINEL
        ];
        assert_eq!(
            SpdpDiscoveredParticipantData::from_bytes(&data).unwrap(),
            expected
        );
    }

    #[test]
    fn builtin_endpoint_set_security_constants() {
        assert_eq!(
            BuiltinEndpointSet::SEDP_BUILTIN_PUBLICATIONS_SECURE_WRITER,
            1 << 16
        );
        assert_eq!(
            BuiltinEndpointSet::SEDP_BUILTIN_PUBLICATIONS_SECURE_READER,
            1 << 17
        );
        assert_eq!(
            BuiltinEndpointSet::SEDP_BUILTIN_SUBSCRIPTIONS_SECURE_WRITER,
            1 << 18
        );
        assert_eq!(
            BuiltinEndpointSet::SEDP_BUILTIN_SUBSCRIPTIONS_SECURE_READER,
            1 << 19
        );
        assert_eq!(
            BuiltinEndpointSet::BUILTIN_PARTICIPANT_MESSAGE_SECURE_WRITER,
            1 << 20
        );
        assert_eq!(
            BuiltinEndpointSet::BUILTIN_PARTICIPANT_MESSAGE_SECURE_READER,
            1 << 21
        );
        assert_eq!(
            BuiltinEndpointSet::BUILTIN_PARTICIPANT_STATELESS_MESSAGE_WRITER,
            1 << 22
        );
        assert_eq!(
            BuiltinEndpointSet::BUILTIN_PARTICIPANT_STATELESS_MESSAGE_READER,
            1 << 23
        );
        assert_eq!(
            BuiltinEndpointSet::BUILTIN_PARTICIPANT_VOLATILE_MESSAGE_SECURE_WRITER,
            1 << 24
        );
        assert_eq!(
            BuiltinEndpointSet::BUILTIN_PARTICIPANT_VOLATILE_MESSAGE_SECURE_READER,
            1 << 25
        );
        assert_eq!(
            BuiltinEndpointSet::SPDP_BUILTIN_PARTICIPANT_SECURE_WRITER,
            1 << 26
        );
        assert_eq!(
            BuiltinEndpointSet::SPDP_BUILTIN_PARTICIPANT_SECURE_READER,
            1 << 27
        );
    }
}
