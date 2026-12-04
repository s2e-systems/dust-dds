use super::parameter_id_values::{
    DEFAULT_EXPECTS_INLINE_QOS, PID_DATA_REPRESENTATION, PID_DATA_TAGS, PID_DEADLINE,
    PID_DESTINATION_ORDER, PID_DURABILITY, PID_ENDPOINT_GUID,
    PID_ENDPOINT_SECURITY_PROTECTION_INFO, PID_ENDPOINT_SECURITY_SYMMETRIC_CIPHER_ALGORITHM_INFO,
    PID_EXPECTS_INLINE_QOS, PID_GROUP_DATA, PID_GROUP_ENTITYID, PID_LATENCY_BUDGET, PID_LIVELINESS,
    PID_MULTICAST_LOCATOR, PID_OWNERSHIP, PID_PARTICIPANT_GUID, PID_PARTITION, PID_PRESENTATION,
    PID_RELIABILITY, PID_TIME_BASED_FILTER, PID_TOPIC_DATA, PID_TOPIC_NAME, PID_TYPE_NAME,
    PID_UNICAST_LOCATOR, PID_USER_DATA,
};
use crate::{
    builtin_topics::{
        BuiltInTopicKey, SubscriptionBuiltinTopicData, SubscriptionBuiltinTopicDataSecure,
    },
    dcps::data_representation_builtin_endpoints::{
        parameter_id_values::{PID_TYPE_CONSISTENCY_ENFORCEMENT, PID_TYPE_INFORMATION},
        rtps_data_representation::{CdrResult, ParameterList},
        rtps_data_representation_serialization::ParameterListSerializer,
    },
    infrastructure::qos_policy::{
        DEFAULT_RELIABILITY_QOS_POLICY_DATA_READER_AND_TOPICS, DataRepresentationQosPolicy,
        DataTags, DeadlineQosPolicy, DestinationOrderQosPolicy, DurabilityQosPolicy,
        GroupDataQosPolicy, LatencyBudgetQosPolicy, LivelinessQosPolicy, OwnershipQosPolicy,
        PartitionQosPolicy, PresentationQosPolicy, TimeBasedFilterQosPolicy, TopicDataQosPolicy,
        UserDataQosPolicy, XCDR_DATA_REPRESENTATION, XCDR2_DATA_REPRESENTATION,
    },
    transport::types::{ENTITYID_UNKNOWN, EntityId, Guid, Locator},
};
use alloc::{vec, vec::Vec};

#[derive(Debug, PartialEq, Eq, Clone)]
pub struct ReaderProxy {
    pub remote_reader_guid: Guid,
    pub remote_group_entity_id: EntityId,
    pub unicast_locator_list: Vec<Locator>,
    pub multicast_locator_list: Vec<Locator>,
    pub expects_inline_qos: bool,
}

#[derive(Debug, PartialEq, Eq, Clone)]
pub struct DiscoveredReaderData {
    pub(crate) dds_subscription_data: SubscriptionBuiltinTopicData,
    pub(crate) reader_proxy: ReaderProxy,
}

#[derive(Debug, PartialEq, Eq, Clone)]
pub struct DiscoveredReaderDataSecure {
    pub(crate) dds_subscription_data: SubscriptionBuiltinTopicDataSecure,
    pub(crate) reader_proxy: ReaderProxy,
}

impl SubscriptionBuiltinTopicData {
    fn write_parameters(self, pl: &mut ParameterListSerializer<'_>) {
        pl.write_xcdr1_parameter(PID_ENDPOINT_GUID, self.key);
        pl.write_xcdr1_parameter(PID_PARTICIPANT_GUID, self.participant_key);
        pl.write_xcdr1_parameter(PID_TOPIC_NAME, self.topic_name);
        pl.write_xcdr1_parameter(PID_TYPE_NAME, self.type_name);

        if let Some(type_information) = self.type_information {
            pl.write_xcdr2_parameter(PID_TYPE_INFORMATION, type_information);
        }
        if self.durability != DurabilityQosPolicy::default() {
            pl.write_xcdr1_parameter(PID_DURABILITY, self.durability);
        }
        if self.deadline != DeadlineQosPolicy::default() {
            pl.write_xcdr1_parameter(PID_DEADLINE, self.deadline);
        }
        if self.latency_budget != LatencyBudgetQosPolicy::default() {
            pl.write_xcdr1_parameter(PID_LATENCY_BUDGET, self.latency_budget);
        }
        if self.liveliness != LivelinessQosPolicy::default() {
            pl.write_xcdr1_parameter(PID_LIVELINESS, self.liveliness);
        }
        if self.reliability != DEFAULT_RELIABILITY_QOS_POLICY_DATA_READER_AND_TOPICS {
            pl.write_xcdr1_parameter(PID_RELIABILITY, self.reliability);
        }
        if self.ownership != OwnershipQosPolicy::default() {
            pl.write_xcdr1_parameter(PID_OWNERSHIP, self.ownership);
        }
        if self.destination_order != DestinationOrderQosPolicy::default() {
            pl.write_xcdr1_parameter(PID_DESTINATION_ORDER, self.destination_order);
        }
        if self.user_data != UserDataQosPolicy::default() {
            pl.write_xcdr1_parameter(PID_USER_DATA, self.user_data);
        }
        if self.time_based_filter != TimeBasedFilterQosPolicy::default() {
            pl.write_xcdr1_parameter(PID_TIME_BASED_FILTER, self.time_based_filter);
        }
        if self.presentation != PresentationQosPolicy::default() {
            pl.write_xcdr1_parameter(PID_PRESENTATION, self.presentation);
        }
        if self.partition != PartitionQosPolicy::default() {
            pl.write_xcdr1_parameter(PID_PARTITION, self.partition);
        }
        if self.topic_data != TopicDataQosPolicy::default() {
            pl.write_xcdr1_parameter(PID_TOPIC_DATA, self.topic_data);
        }
        if self.group_data != GroupDataQosPolicy::default() {
            pl.write_xcdr1_parameter(PID_GROUP_DATA, self.group_data);
        }
        if self.representation != DataRepresentationQosPolicy::default() {
            pl.write_xcdr1_parameter(PID_DATA_REPRESENTATION, self.representation);
        } else {
            pl.write_xcdr1_parameter(
                PID_DATA_REPRESENTATION,
                DataRepresentationQosPolicy {
                    value: vec![XCDR_DATA_REPRESENTATION, XCDR2_DATA_REPRESENTATION],
                },
            );
        }
        if self.protection_info != Default::default() {
            pl.write_xcdr1_parameter(PID_ENDPOINT_SECURITY_PROTECTION_INFO, self.protection_info);
        }
        if self.symmetric_cipher != Default::default() {
            pl.write_xcdr1_parameter(
                PID_ENDPOINT_SECURITY_SYMMETRIC_CIPHER_ALGORITHM_INFO,
                self.symmetric_cipher,
            );
        }

        // For interoperability reasons this is unconditionally sent and the if clause remains commented out
        // if dds_subscription_data.type_consistency
        //     != TypeConsistencyEnforcementQosPolicy::default()
        // {
        pl.write_xcdr1_parameter(PID_TYPE_CONSISTENCY_ENFORCEMENT, self.type_consistency);
        // }
    }

    fn read_parameters(pl: &ParameterList<'_>) -> CdrResult<SubscriptionBuiltinTopicData> {
        Ok(Self {
            key: pl.get_optional_parameter_xdcr(PID_ENDPOINT_GUID, Default::default())?,
            participant_key: pl
                .get_optional_parameter_xdcr(PID_PARTICIPANT_GUID, Default::default())?,
            topic_name: pl.get_optional_parameter_xdcr(PID_TOPIC_NAME, Default::default())?,
            type_name: pl.get_optional_parameter_xdcr(PID_TYPE_NAME, Default::default())?,
            type_information: pl
                .get_optional_parameter_xdcr2(PID_TYPE_INFORMATION)
                .unwrap_or_default(),
            durability: pl.get_optional_parameter_xdcr(PID_DURABILITY, Default::default())?,
            deadline: pl.get_optional_parameter_xdcr(PID_DEADLINE, Default::default())?,
            latency_budget: pl
                .get_optional_parameter_xdcr(PID_LATENCY_BUDGET, Default::default())?,
            liveliness: pl.get_optional_parameter_xdcr(PID_LIVELINESS, Default::default())?,
            reliability: pl.get_optional_parameter_xdcr(
                PID_RELIABILITY,
                DEFAULT_RELIABILITY_QOS_POLICY_DATA_READER_AND_TOPICS,
            )?,
            ownership: pl.get_optional_parameter_xdcr(PID_OWNERSHIP, Default::default())?,
            destination_order: pl
                .get_optional_parameter_xdcr(PID_DESTINATION_ORDER, Default::default())?,
            user_data: pl.get_optional_parameter_xdcr(PID_USER_DATA, Default::default())?,
            time_based_filter: pl
                .get_optional_parameter_xdcr(PID_TIME_BASED_FILTER, Default::default())?,
            presentation: pl.get_optional_parameter_xdcr(PID_PRESENTATION, Default::default())?,
            partition: pl.get_optional_parameter_xdcr(PID_PARTITION, Default::default())?,
            topic_data: pl.get_optional_parameter_xdcr(PID_TOPIC_DATA, Default::default())?,
            group_data: pl.get_optional_parameter_xdcr(PID_GROUP_DATA, Default::default())?,
            representation: pl
                .get_optional_parameter_xdcr(PID_DATA_REPRESENTATION, Default::default())?,
            type_consistency: pl.get_optional_parameter_xdcr(
                PID_TYPE_CONSISTENCY_ENFORCEMENT,
                Default::default(),
            )?,
            protection_info: pl.get_optional_parameter_xdcr(
                PID_ENDPOINT_SECURITY_PROTECTION_INFO,
                Default::default(),
            )?,
            symmetric_cipher: pl.get_optional_parameter_xdcr(
                PID_ENDPOINT_SECURITY_SYMMETRIC_CIPHER_ALGORITHM_INFO,
                Default::default(),
            )?,
        })
    }
}

impl ReaderProxy {
    fn write_parameters(self, pl: &mut ParameterListSerializer<'_>) {
        if self.remote_group_entity_id != ENTITYID_UNKNOWN {
            pl.write_cdr_parameter(PID_GROUP_ENTITYID, self.remote_group_entity_id);
        }
        for l in self.unicast_locator_list {
            pl.write_cdr_parameter(PID_UNICAST_LOCATOR, l);
        }
        for l in self.multicast_locator_list {
            pl.write_cdr_parameter(PID_MULTICAST_LOCATOR, l);
        }
        if self.expects_inline_qos != DEFAULT_EXPECTS_INLINE_QOS {
            pl.write_cdr_parameter(PID_EXPECTS_INLINE_QOS, self.expects_inline_qos);
        }
    }

    fn read_paramters(pl: &ParameterList<'_>) -> CdrResult<Self> {
        Ok(Self {
            remote_reader_guid: Guid::from(
                pl.get_optional_parameter_xdcr::<BuiltInTopicKey>(
                    PID_ENDPOINT_GUID,
                    Default::default(),
                )?
                .value,
            ),
            remote_group_entity_id: pl
                .get_optional_parameter(PID_GROUP_ENTITYID, ENTITYID_UNKNOWN)?,
            unicast_locator_list: pl.get_locator_list(PID_UNICAST_LOCATOR)?,
            multicast_locator_list: pl.get_locator_list(PID_MULTICAST_LOCATOR)?,
            expects_inline_qos: pl
                .get_optional_parameter(PID_EXPECTS_INLINE_QOS, DEFAULT_EXPECTS_INLINE_QOS)?,
        })
    }
}

impl DiscoveredReaderData {
    pub fn into_bytes(self) -> Vec<u8> {
        let mut buffer = Vec::new();
        let mut pl = ParameterListSerializer::new(&mut buffer);
        pl.write_header();
        self.dds_subscription_data.write_parameters(&mut pl);
        self.reader_proxy.write_parameters(&mut pl);
        pl.write_sentinel();
        buffer
    }

    pub fn from_bytes(bytes: &[u8]) -> CdrResult<Self> {
        let pl = ParameterList::new(bytes)?;
        let dds_subscription_data = SubscriptionBuiltinTopicData::read_parameters(&pl)?;
        let reader_proxy = ReaderProxy::read_paramters(&pl)?;
        Ok(DiscoveredReaderData {
            dds_subscription_data,
            reader_proxy,
        })
    }
}

impl DiscoveredReaderDataSecure {
    pub fn into_bytes(self) -> Vec<u8> {
        let mut buffer = Vec::new();
        let mut pl = ParameterListSerializer::new(&mut buffer);
        pl.write_header();
        self.dds_subscription_data.parent.write_parameters(&mut pl);
        if self.dds_subscription_data.data_tags != DataTags::default() {
            pl.write_xcdr1_parameter(PID_DATA_TAGS, self.dds_subscription_data.data_tags);
        }
        self.reader_proxy.write_parameters(&mut pl);
        pl.write_sentinel();
        buffer
    }

    pub fn from_bytes(bytes: &[u8]) -> CdrResult<Self> {
        let pl = ParameterList::new(bytes)?;
        let parent = SubscriptionBuiltinTopicData::read_parameters(&pl)?;
        let reader_proxy = ReaderProxy::read_paramters(&pl)?;
        let data_tags = pl.get_optional_parameter_xdcr(PID_DATA_TAGS, Default::default())?;
        Ok(DiscoveredReaderDataSecure {
            dds_subscription_data: SubscriptionBuiltinTopicDataSecure { parent, data_tags },
            reader_proxy,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        builtin_topics::BuiltInTopicKey,
        transport::types::{
            BUILT_IN_WRITER_WITH_KEY, EntityId, Guid, USER_DEFINED_READER_WITH_KEY,
            USER_DEFINED_UNKNOWN,
        },
        xtypes::type_support::_String,
    };

    #[test]
    fn serialize_all_default() {
        let data = DiscoveredReaderData {
            dds_subscription_data: SubscriptionBuiltinTopicData {
                key: BuiltInTopicKey {
                    value: [1, 0, 0, 0, 2, 0, 0, 0, 3, 0, 0, 0, 4, 0, 0, 0],
                },
                participant_key: BuiltInTopicKey {
                    value: [6, 0, 0, 0, 7, 0, 0, 0, 8, 0, 0, 0, 9, 0, 0, 0],
                },
                topic_name: _String {
                    value: "ab".to_string(),
                },
                type_name: _String {
                    value: "cd".to_string(),
                },
                type_information: None,
                durability: Default::default(),
                deadline: Default::default(),
                latency_budget: Default::default(),
                liveliness: Default::default(),
                reliability: DEFAULT_RELIABILITY_QOS_POLICY_DATA_READER_AND_TOPICS,
                ownership: Default::default(),
                destination_order: Default::default(),
                user_data: Default::default(),
                time_based_filter: Default::default(),
                presentation: Default::default(),
                partition: Default::default(),
                topic_data: Default::default(),
                group_data: Default::default(),
                representation: Default::default(),
                type_consistency: Default::default(),
                protection_info: Default::default(),
                symmetric_cipher: Default::default(),
            },
            reader_proxy: ReaderProxy {
                remote_reader_guid: Guid::new(
                    [5; 12],
                    EntityId::new([11, 12, 13], USER_DEFINED_READER_WITH_KEY),
                ),
                remote_group_entity_id: EntityId::new([21, 22, 23], BUILT_IN_WRITER_WITH_KEY),
                unicast_locator_list: vec![],
                multicast_locator_list: vec![],
                expects_inline_qos: false,
            },
        }
        .into_bytes();

        let expected = [
            0x00, 0x03, 0x00, 0x00, // PL_CDR_LE
            0x5a, 0x00, 16, 0, //PID_ENDPOINT_GUID, length
            1, 0, 0, 0, // ,
            2, 0, 0, 0, // ,
            3, 0, 0, 0, // ,
            4, 0, 0, 0, // ,
            0x50, 0x00, 16, 0, //PID_PARTICIPANT_GUID, length
            6, 0, 0, 0, // ,
            7, 0, 0, 0, // ,
            8, 0, 0, 0, // ,
            9, 0, 0, 0, // ,
            0x05, 0x00, 0x08, 0x00, // PID_TOPIC_NAME, Length: 8
            3, 0x00, 0x00, 0x00, // string length (incl. terminator)
            b'a', b'b', 0, 0x00, // string + padding (1 byte)
            0x07, 0x00, 0x08, 0x00, // PID_TYPE_NAME, Length: 8
            3, 0x00, 0x00, 0x00, // string length (incl. terminator)
            b'c', b'd', 0, 0x00, // string + padding (1 byte)
            0x73, 0x00, 8, 0, // PID_DATA_REPRESENTATION, length
            2, 0, 0, 0, //
            0, 0, 2, 0, //
            0x74, 0x00, 8, 0, // PID_TYPE_CONSISTENCY_ENFORCEMENT, length
            1, 0, 1, 1, 0, 0, 0, 0, //
            0x53, 0x00, 4, 0, //PID_GROUP_ENTITYID
            21, 22, 23, 0xc2, //
            0x01, 0x00, 0x00, 0x00, // PID_SENTINEL, length
        ];
        assert_eq!(data, expected.to_vec());
    }

    #[test]
    fn serialize_with_partition() {
        let data = DiscoveredReaderData {
            dds_subscription_data: SubscriptionBuiltinTopicData {
                key: BuiltInTopicKey {
                    value: [1, 0, 0, 0, 2, 0, 0, 0, 3, 0, 0, 0, 4, 0, 0, 0],
                },
                participant_key: BuiltInTopicKey {
                    value: [6, 0, 0, 0, 7, 0, 0, 0, 8, 0, 0, 0, 9, 0, 0, 0],
                },
                topic_name: _String {
                    value: "ab".to_string(),
                },
                type_name: _String {
                    value: "cd".to_string(),
                },
                type_information: None,
                durability: Default::default(),
                deadline: Default::default(),
                latency_budget: Default::default(),
                liveliness: Default::default(),
                reliability: DEFAULT_RELIABILITY_QOS_POLICY_DATA_READER_AND_TOPICS,
                ownership: Default::default(),
                destination_order: Default::default(),
                user_data: Default::default(),
                time_based_filter: Default::default(),
                presentation: Default::default(),
                partition: PartitionQosPolicy {
                    name: vec![String::from("one"), String::from("two")],
                },
                topic_data: Default::default(),
                group_data: Default::default(),
                representation: Default::default(),
                type_consistency: Default::default(),
                protection_info: Default::default(),
                symmetric_cipher: Default::default(),
            },
            reader_proxy: ReaderProxy {
                remote_reader_guid: Guid::new(
                    [5; 12],
                    EntityId::new([11, 12, 13], USER_DEFINED_READER_WITH_KEY),
                ),
                remote_group_entity_id: EntityId::new([21, 22, 23], BUILT_IN_WRITER_WITH_KEY),
                unicast_locator_list: vec![],
                multicast_locator_list: vec![],
                expects_inline_qos: false,
            },
        }
        .into_bytes();

        let expected = [
            0x00, 0x03, 0x00, 0x00, // PL_CDR_LE
            0x5a, 0x00, 16, 0, //PID_ENDPOINT_GUID, length
            1, 0, 0, 0, // ,
            2, 0, 0, 0, // ,
            3, 0, 0, 0, // ,
            4, 0, 0, 0, // ,
            0x50, 0x00, 16, 0, //PID_PARTICIPANT_GUID, length
            6, 0, 0, 0, // ,
            7, 0, 0, 0, // ,
            8, 0, 0, 0, // ,
            9, 0, 0, 0, // ,
            0x05, 0x00, 0x08, 0x00, // PID_TOPIC_NAME, Length: 8
            3, 0x00, 0x00, 0x00, // string length (incl. terminator)
            b'a', b'b', 0, 0x00, // string + padding (1 byte)
            0x07, 0x00, 0x08, 0x00, // PID_TYPE_NAME, Length: 8
            3, 0x00, 0x00, 0x00, // string length (incl. terminator)
            b'c', b'd', 0, 0x00, // string + padding (1 byte)
            0x29, 0x00, 20, 0, // PID_PARTITION, length
            2, 0, 0, 0, // vec length
            4, 0, 0, 0, // String length
            b'o', b'n', b'e', 0, // String
            4, 0, 0, 0, // String length
            b't', b'w', b'o', 0, // String
            0x73, 0x00, 8, 0, // PID_DATA_REPRESENTATION, length
            2, 0, 0, 0, //
            0, 0, 2, 0, //
            0x74, 0x00, 8, 0, // PID_TYPE_CONSISTENCY_ENFORCEMENT, length
            1, 0, 1, 1, 0, 0, 0, 0, //
            0x53, 0x00, 4, 0, //PID_GROUP_ENTITYID
            21, 22, 23, 0xc2, //
            0x01, 0x00, 0x00, 0x00, // PID_SENTINEL, length
        ];
        assert_eq!(data, expected.to_vec());
    }

    #[test]
    fn deserialize_all_default() {
        let expected = DiscoveredReaderData {
            reader_proxy: ReaderProxy {
                remote_reader_guid: Guid::new(
                    [1, 0, 0, 0, 2, 0, 0, 0, 3, 0, 0, 0],
                    EntityId::new([4, 0, 0], USER_DEFINED_UNKNOWN),
                ),
                remote_group_entity_id: EntityId::new([21, 22, 23], BUILT_IN_WRITER_WITH_KEY),
                unicast_locator_list: vec![],
                multicast_locator_list: vec![],
                expects_inline_qos: false,
            },
            dds_subscription_data: SubscriptionBuiltinTopicData {
                key: BuiltInTopicKey {
                    value: [1, 0, 0, 0, 2, 0, 0, 0, 3, 0, 0, 0, 4, 0, 0, 0],
                },
                participant_key: BuiltInTopicKey {
                    value: [6, 0, 0, 0, 7, 0, 0, 0, 8, 0, 0, 0, 9, 0, 0, 0],
                },
                topic_name: _String {
                    value: "ab".to_string(),
                },
                type_name: _String {
                    value: "cd".to_string(),
                },
                type_information: None,
                durability: Default::default(),
                deadline: Default::default(),
                latency_budget: Default::default(),
                liveliness: Default::default(),
                reliability: DEFAULT_RELIABILITY_QOS_POLICY_DATA_READER_AND_TOPICS,
                ownership: Default::default(),
                destination_order: Default::default(),
                user_data: Default::default(),
                time_based_filter: Default::default(),
                presentation: Default::default(),
                partition: Default::default(),
                topic_data: Default::default(),
                group_data: Default::default(),
                representation: Default::default(),
                type_consistency: Default::default(),
                protection_info: Default::default(),
                symmetric_cipher: Default::default(),
            },
        };

        let data = [
            0x00, 0x03, 0x00, 0x00, // PL_CDR_LE
            0x53, 0x00, 4, 0, //PID_GROUP_ENTITYID
            21, 22, 23, 0xc2, // u8[3], u8
            0x5a, 0x00, 16, 0, //PID_ENDPOINT_GUID, length
            1, 0, 0, 0, // ,
            2, 0, 0, 0, // ,
            3, 0, 0, 0, // ,
            4, 0, 0, 0, // ,
            0x50, 0x00, 16, 0, //PID_PARTICIPANT_GUID, length
            6, 0, 0, 0, // ,
            7, 0, 0, 0, // ,
            8, 0, 0, 0, // ,
            9, 0, 0, 0, // ,
            0x05, 0x00, 0x08, 0x00, // PID_TOPIC_NAME, Length: 8
            3, 0x00, 0x00, 0x00, // string length (incl. terminator)
            b'a', b'b', 0, 0x00, // string + padding (1 byte)
            0x07, 0x00, 0x08, 0x00, // PID_TYPE_NAME, Length: 8
            3, 0x00, 0x00, 0x00, // string length (incl. terminator)
            b'c', b'd', 0, 0x00, // string + padding (1 byte)
            0x01, 0x00, 0x00, 0x00, // PID_SENTINEL, length
        ];

        assert_eq!(DiscoveredReaderData::from_bytes(&data).unwrap(), expected);
    }

    #[test]
    fn deserialize_all_default_from_bytes() {
        let expected = DiscoveredReaderData {
            reader_proxy: ReaderProxy {
                remote_reader_guid: Guid::new(
                    [1, 0, 0, 0, 2, 0, 0, 0, 3, 0, 0, 0],
                    EntityId::new([4, 0, 0], USER_DEFINED_UNKNOWN),
                ),
                remote_group_entity_id: EntityId::new([21, 22, 23], BUILT_IN_WRITER_WITH_KEY),
                unicast_locator_list: vec![],
                multicast_locator_list: vec![],
                expects_inline_qos: false,
            },
            dds_subscription_data: SubscriptionBuiltinTopicData {
                key: BuiltInTopicKey {
                    value: [1, 0, 0, 0, 2, 0, 0, 0, 3, 0, 0, 0, 4, 0, 0, 0],
                },
                participant_key: BuiltInTopicKey {
                    value: [6, 0, 0, 0, 7, 0, 0, 0, 8, 0, 0, 0, 9, 0, 0, 0],
                },
                topic_name: _String {
                    value: "ab".to_string(),
                },
                type_name: _String {
                    value: "cd".to_string(),
                },
                type_information: None,
                durability: Default::default(),
                deadline: Default::default(),
                latency_budget: Default::default(),
                liveliness: Default::default(),
                reliability: DEFAULT_RELIABILITY_QOS_POLICY_DATA_READER_AND_TOPICS,
                ownership: Default::default(),
                destination_order: Default::default(),
                user_data: Default::default(),
                time_based_filter: Default::default(),
                presentation: Default::default(),
                partition: Default::default(),
                topic_data: Default::default(),
                group_data: Default::default(),
                representation: Default::default(),
                type_consistency: Default::default(),
                protection_info: Default::default(),
                symmetric_cipher: Default::default(),
            },
        };

        let data = [
            0x00, 0x03, 0x00, 0x00, // PL_CDR_LE
            0x53, 0x00, 4, 0, //PID_GROUP_ENTITYID
            21, 22, 23, 0xc2, // u8[3], u8
            0x5a, 0x00, 16, 0, //PID_ENDPOINT_GUID, length
            1, 0, 0, 0, // ,
            2, 0, 0, 0, // ,
            3, 0, 0, 0, // ,
            4, 0, 0, 0, // ,
            0x50, 0x00, 16, 0, //PID_PARTICIPANT_GUID, length
            6, 0, 0, 0, // ,
            7, 0, 0, 0, // ,
            8, 0, 0, 0, // ,
            9, 0, 0, 0, // ,
            0x05, 0x00, 0x08, 0x00, // PID_TOPIC_NAME, Length: 8
            3, 0x00, 0x00, 0x00, // string length (incl. terminator)
            b'a', b'b', 0, 0x00, // string + padding (1 byte)
            0x07, 0x00, 0x08, 0x00, // PID_TYPE_NAME, Length: 8
            3, 0x00, 0x00, 0x00, // string length (incl. terminator)
            b'c', b'd', 0, 0x00, // string + padding (1 byte)
            0x01, 0x00, 0x00, 0x00, // PID_SENTINEL, length
        ];

        assert_eq!(DiscoveredReaderData::from_bytes(&data).unwrap(), expected);
    }
}
