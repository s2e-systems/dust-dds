use alloc::{string::String, vec, vec::Vec};
use tracing::info;

use crate::{
    builtin_topics::{
        BuiltInTopicKey, ParticipantGenericMessage, ParticipantMessageData, TopicBuiltinTopicData,
    },
    dcps::{
        data_representation_builtin_endpoints::{
            discovered_reader_data::{DiscoveredReaderData, DiscoveredReaderDataSecure},
            discovered_topic_data::DiscoveredTopicData,
            discovered_writer_data::{DiscoveredWriterData, DiscoveredWriterDataSecure},
            spdp_discovered_participant_data::{
                SpdpDiscoveredParticipantData, SpdpDiscoveredParticipantDataSecure,
            },
            type_lookup::{TypeLookupReply, TypeLookupRequest},
        },
        dcps_domain_participant::{
            builtin_constants::{
                ENTITYID_SPDP_BUILTIN_PARTICIPANT_READER, ENTITYID_SPDP_BUILTIN_PARTICIPANT_WRITER,
            },
            data_reader_entity::{AddChangeResult, DataReaderEntity},
            data_writer_entity::DataWriterEntity,
            participant_entity::DcpsDomainParticipant,
            reader_methods::deserialize_topic_type,
            security_methods::RemoteParticipantSecurityHandles,
            topic_entity::get_topic_type_support,
        },
        listeners::domain_participant_listener::ListenerMail,
        xtypes_glue::key_and_instance_handle::{
            KeyHolderType, get_instance_handle_from_dynamic_data,
        },
    },
    dds_async::{
        data_reader::DataReaderAsync, domain_participant::DomainParticipantAsync,
        subscriber::SubscriberAsync,
    },
    infrastructure::{
        instance::InstanceHandle,
        qos_policy::{
            HistoryQosPolicy, LifespanQosPolicy, PresentationQosPolicyAccessScopeKind,
            ResourceLimitsQosPolicy, TransportPriorityQosPolicy,
        },
        status::StatusKind,
        time::Time,
    },
    rtps::{
        behavior_types::Duration as RtpsDuration,
        cache_change::{CacheChangeRead, CacheChangeWrite},
        message_creator::{write_raw_submessages_into_transport, write_submessages_into_transport},
        message_receiver::MessageReceiver,
        reader_proxy::RtpsReaderProxy,
        stateful_reader::RtpsStatefulReader,
        stateful_writer::{REPAIR_BURST_BYTES, RtpsStatefulWriter},
        stateless_writer::RtpsStatelessWriter,
        types::{
            ChangeKind, PROTOCOLVERSION, ReliabilityKind, SEQUENCENUMBER_UNKNOWN, TopicKind,
            VENDOR_ID_S2E,
        },
        writer_proxy::MAX_OUT_OF_ORDER_WINDOW,
    },
    rtps_messages::{
        overall_structure::{
            RtpsMessageHeader, RtpsMessageRead, RtpsSubmessageReadKind, Submessage,
            write_raw_rtps_message, write_submessage_into_bytes_vec,
        },
        submessage_elements::{FragmentNumberSet, SequenceNumberSet},
        submessages::{
            ack_nack::AckNackSubmessage,
            data::{DataSubmessage, DataSubmessageWrite},
            data_frag::{DataFragSubmessage, DataFragSubmessageWrite},
            gap::GapSubmessage,
            heartbeat::HeartbeatSubmessage,
            info_destination::InfoDestinationSubmessage,
            info_timestamp::InfoTimestampSubmessage,
            nack_frag::NackFragSubmessage,
        },
    },
    security::builtin_constants::{
        ENTITYID_P2P_BUILTIN_PARTICIPANT_STATELESS_READER,
        ENTITYID_P2P_BUILTIN_PARTICIPANT_STATELESS_WRITER,
    },
    security::{plugins::cryptographic::Cryptographic, types::ParticipantSecurityConfig},
    transport::types::{ENTITYID_UNKNOWN, Guid},
    xtypes::{
        deserializer::deserialize_top_level_type,
        type_support::{Type, TypeSupport},
    },
};

impl DcpsDomainParticipant {
    #[tracing::instrument(skip(self, access_control_plugin, remote_handles))]
    pub fn process_user_defined_received_cache_changes<
        Auth: crate::security::plugins::authentication::Authentication,
        Access: crate::security::plugins::access_control::AccessControl,
    >(
        &mut self,
        reception_timestamp: Time,
        mut access_control_plugin: Option<&mut Access>,
        remote_handles: &[RemoteParticipantSecurityHandles<Auth, Access>],
    ) {
        let security_enabled = self.security_info.is_some();
        let dcps_sender = self.dcps_sender.clone();
        let domain_id = self.domain_participant.domain_id;
        let dp_instance_handle = self.domain_participant.instance_handle;
        let local_prefix = Guid::from(<[u8; 16]>::from(dp_instance_handle)).prefix();
        let dp_listener_mask = self.domain_participant.listener_mask;
        let dp_listener_sender = &self.domain_participant.listener_sender;
        let discovered_participant_list = &mut self.domain_participant.discovered_participant_list;
        let content_filtered_topic_list = &self.domain_participant.content_filtered_topic_list;
        let locally_created_topic_list = &self.domain_participant.locally_created_topic_list;
        let type_register = &self.domain_participant.type_register;

        for subscriber in &mut self.domain_participant.user_defined_subscriber_list {
            let subscriber_handle = subscriber.subscriber_entity.instance_handle;
            let subscriber_listener_mask = subscriber.listener_mask;
            let subscriber_listener_sender = subscriber.listener_sender.clone();
            let subscriber_qos = subscriber.subscriber_entity.qos.clone();
            let subscriber_presentation = subscriber_qos.presentation.clone();
            let (subscriber_status_condition, data_reader_list) = (
                &mut subscriber.status_condition,
                &mut subscriber.data_reader_list,
            );

            loop {
                let finished_group_coherent_set = if subscriber_presentation.coherent_access
                    && subscriber_presentation.access_scope
                        == PresentationQosPolicyAccessScopeKind::Group
                {
                    find_finished_group_coherent_set(data_reader_list)
                } else {
                    None
                };

                for data_reader in data_reader_list.iter_mut() {
                    if !data_reader.has_available_changes() {
                        continue;
                    }

                    let Some(type_support) = get_topic_type_support(
                        &data_reader.topic_name,
                        content_filtered_topic_list,
                        locally_created_topic_list,
                        type_register,
                    ) else {
                        tracing::warn!(topic_name = ?data_reader.topic_name, "Failed to find type support for reader");
                        continue;
                    };

                    let content_filtered_topic = content_filtered_topic_list
                        .iter()
                        .find(|t| t.topic_name == data_reader.topic_name);

                    let reader_topic = if let Some(content_filtered_topic) = content_filtered_topic
                    {
                        let Some(reader_topic) = locally_created_topic_list
                            .iter()
                            .find(|t| t.topic_name == content_filtered_topic.related_topic_name)
                        else {
                            tracing::warn!(topic_name = ?data_reader.topic_name, "Failed to find related_topic_name for reader");
                            continue;
                        };
                        reader_topic
                    } else {
                        let Some(reader_topic) = locally_created_topic_list
                            .iter()
                            .find(|t| t.topic_name == data_reader.topic_name)
                        else {
                            tracing::warn!(topic_name = ?data_reader.topic_name, "Failed to find topic for reader");
                            continue;
                        };
                        reader_topic
                    };
                    let reader_type_name = &reader_topic.type_name;
                    let is_write_protected = data_reader
                        .security_config
                        .as_ref()
                        .map(|c| c.parent.is_write_protected)
                        .or_else(|| {
                            reader_topic
                                .security_config
                                .as_ref()
                                .map(|c| c.is_write_protected)
                        })
                        .unwrap_or(false);
                    let local_subscription_data =
                        (security_enabled && is_write_protected).then(|| {
                            crate::builtin_topics::SubscriptionBuiltinTopicData {
                                key: BuiltInTopicKey {
                                    value: data_reader.transport_reader.guid().into(),
                                },
                                participant_key: BuiltInTopicKey {
                                    value: dp_instance_handle.into(),
                                },
                                topic_name: String::from(reader_topic.topic_name.as_ref()).into(),
                                type_name: String::from(reader_topic.type_name.as_ref()).into(),
                                type_information: None,
                                durability: data_reader.qos.durability.clone(),
                                deadline: data_reader.qos.deadline.clone(),
                                latency_budget: data_reader.qos.latency_budget.clone(),
                                liveliness: data_reader.qos.liveliness.clone(),
                                reliability: data_reader.qos.reliability.clone(),
                                ownership: data_reader.qos.ownership.clone(),
                                destination_order: data_reader.qos.destination_order.clone(),
                                user_data: data_reader.qos.user_data.clone(),
                                time_based_filter: data_reader.qos.time_based_filter.clone(),
                                presentation: subscriber_qos.presentation.clone(),
                                partition: subscriber_qos.partition.clone(),
                                topic_data: reader_topic.qos.topic_data.clone(),
                                group_data: subscriber_qos.group_data.clone(),
                                representation: data_reader.qos.representation.clone(),
                                type_consistency: data_reader.qos.type_consistency.clone(),
                                protection_info: data_reader
                                    .security_config
                                    .as_ref()
                                    .map(Into::into)
                                    .unwrap_or_default(),
                                symmetric_cipher: data_reader
                                    .security_config
                                    .as_ref()
                                    .map(|c| c.algorithm_info.symmetric_cipher)
                                    .unwrap_or_default(),
                            }
                        });

                    let changes_len = data_reader.available_changes().count();
                    let data_reader_handle = data_reader.instance_handle;
                    tracing::trace!(subscriber_handle=?subscriber_handle, data_reader_handle=?data_reader_handle, "Processing {} reader cache changes", changes_len);

                    let mut process_single_cache_change =
                    |cache_change: crate::rtps::cache_change::CacheChangeRead,
                     data_reader: &mut crate::dcps::dcps_domain_participant::user_defined_data_reader::UserDefinedDataReader|
                     -> bool {
                        if let Some(matched_participant) = discovered_participant_list
                            .iter_mut()
                            .find(|x| x.guid_prefix == cache_change.writer_guid.prefix())
                        {
                            matched_participant.last_communication_timestamp = reception_timestamp;
                        }

                        if let Some(content_filtered_topic) = content_filtered_topic {
                            if cache_change.kind == ChangeKind::Alive {
                                let Some(data) = deserialize_topic_type(
                                    &data_reader.topic_name,
                                    type_support,
                                    cache_change.data_value.as_ref(),
                                ) else {
                                    return false;
                                };
                                enum Operator {
                                    LessThan,
                                    Equal,
                                }

                                impl Operator {
                                    fn to_str(&self) -> &'static str {
                                        match self {
                                            Self::Equal => "=",
                                            Self::LessThan => "<=",
                                        }
                                    }

                                    fn compare_string(&self, lhs: &str, rhs: &str) -> bool {
                                        match self {
                                            Self::Equal => lhs == rhs,
                                            Self::LessThan => lhs <= rhs,
                                        }
                                    }
                                    fn compare_int32(&self, lhs: &i32, rhs: &i32) -> bool {
                                        match self {
                                            Self::Equal => lhs == rhs,
                                            Self::LessThan => lhs <= rhs,
                                        }
                                    }
                                }

                                for clause in content_filtered_topic.filter_expression.split("AND") {
                                    let clause = clause
                                        .trim()
                                        .trim_start_matches('(')
                                        .trim_end_matches(')')
                                        .trim();
                                    let mut operators = [Operator::LessThan, Operator::Equal].iter();
                                    let filter = loop {
                                        if let Some(operator) = operators.next() {
                                            if let Some((variable_name, value_expr)) =
                                                clause.split_once(operator.to_str())
                                            {
                                                let trimmed_val = value_expr.trim();
                                                let value_str = if let Some(stripped) =
                                                    trimmed_val.strip_prefix('%')
                                                {
                                                    if let Ok(index) = stripped.parse::<usize>() {
                                                        content_filtered_topic
                                                            .expression_parameters
                                                            .get(index)
                                                            .map(|s| s.as_str())
                                                            .unwrap_or(trimmed_val)
                                                    } else {
                                                        trimmed_val
                                                    }
                                                } else {
                                                    trimmed_val.trim_matches('\'').trim_matches('"')
                                                };
                                                break Some((variable_name, operator, value_str));
                                            }
                                        } else {
                                            break None;
                                        };
                                    };

                                    if let Some((variable_name, comparison_function, value_str)) =
                                        filter
                                    {
                                        let Some(member_id) =
                                            data.get_member_id_by_name(variable_name.trim())
                                        else {
                                            return false;
                                        };
                                        let Ok(member_descriptor) = data.get_descriptor(member_id)
                                        else {
                                            return false;
                                        };
                                        match member_descriptor.r#type.get_kind() {
                                            crate::xtypes::dynamic_type::TypeKind::NONE => todo!(),
                                            crate::xtypes::dynamic_type::TypeKind::BOOLEAN => todo!(),
                                            crate::xtypes::dynamic_type::TypeKind::BYTE => todo!(),
                                            crate::xtypes::dynamic_type::TypeKind::INT16 => todo!(),
                                            crate::xtypes::dynamic_type::TypeKind::INT32 => {
                                                let member_value =
                                                    data.get_int32_value(member_id).unwrap();
                                                let Ok(rhs) = value_str.parse::<i32>() else {
                                                    return false;
                                                };
                                                if !comparison_function
                                                    .compare_int32(member_value, &rhs)
                                                {
                                                    return false;
                                                }
                                            }
                                            crate::xtypes::dynamic_type::TypeKind::INT64 => todo!(),
                                            crate::xtypes::dynamic_type::TypeKind::UINT16 => todo!(),
                                            crate::xtypes::dynamic_type::TypeKind::UINT32 => todo!(),
                                            crate::xtypes::dynamic_type::TypeKind::UINT64 => todo!(),
                                            crate::xtypes::dynamic_type::TypeKind::FLOAT32 => todo!(),
                                            crate::xtypes::dynamic_type::TypeKind::FLOAT64 => todo!(),
                                            crate::xtypes::dynamic_type::TypeKind::FLOAT128 => todo!(),
                                            crate::xtypes::dynamic_type::TypeKind::INT8 => todo!(),
                                            crate::xtypes::dynamic_type::TypeKind::UINT8 => todo!(),
                                            crate::xtypes::dynamic_type::TypeKind::CHAR8 => todo!(),
                                            crate::xtypes::dynamic_type::TypeKind::CHAR16 => todo!(),
                                            crate::xtypes::dynamic_type::TypeKind::STRING8
                                            | crate::xtypes::dynamic_type::TypeKind::STRING16 => {
                                                let member_value =
                                                    data.get_string_value(member_id).unwrap();
                                                if !comparison_function
                                                    .compare_string(member_value.as_str(), value_str)
                                                {
                                                    return false;
                                                }
                                            }
                                            crate::xtypes::dynamic_type::TypeKind::ALIAS => todo!(),
                                            crate::xtypes::dynamic_type::TypeKind::ENUM => todo!(),
                                            crate::xtypes::dynamic_type::TypeKind::BITMASK => todo!(),
                                            crate::xtypes::dynamic_type::TypeKind::ANNOTATION => {
                                                todo!()
                                            }
                                            crate::xtypes::dynamic_type::TypeKind::STRUCTURE => todo!(),
                                            crate::xtypes::dynamic_type::TypeKind::UNION => todo!(),
                                            crate::xtypes::dynamic_type::TypeKind::BITSET => todo!(),
                                            crate::xtypes::dynamic_type::TypeKind::SEQUENCE => todo!(),
                                            crate::xtypes::dynamic_type::TypeKind::ARRAY => todo!(),
                                            crate::xtypes::dynamic_type::TypeKind::MAP => todo!(),
                                        }
                                    } else {
                                        return false;
                                    };
                                }
                            }
                        }

                        let change_instance_handle =
                            if TopicKind::from(&type_support) == TopicKind::NoKey {
                                InstanceHandle::default()
                            } else if let Some(i) = cache_change.instance_handle {
                                InstanceHandle::new(i)
                            } else {
                                match cache_change.kind {
                                    ChangeKind::Alive | ChangeKind::AliveFiltered => {
                                        let Some(data_value) = deserialize_topic_type(
                                            &data_reader.topic_name,
                                            type_support,
                                            cache_change.data_value.as_ref(),
                                        ) else {
                                            tracing::warn!("Failed to deserialize user defined data");
                                            return false;
                                        };
                                        let Ok(instance_handle) =
                                            get_instance_handle_from_dynamic_data(&data_value)
                                        else {
                                            tracing::warn!(
                                                "Failed to get instance handle from dynamic_data"
                                            );
                                            return false;
                                        };
                                        instance_handle
                                    }
                                    ChangeKind::NotAliveDisposed
                                    | ChangeKind::NotAliveUnregistered
                                    | ChangeKind::NotAliveDisposedUnregistered => {
                                        let key_holder = KeyHolderType::new(&type_support);
                                        let Some(dynamic_type) = key_holder.as_dynamic_type() else {
                                            tracing::warn!("Failed to create key holder");
                                            return false;
                                        };

                                        let Ok(data_value) = deserialize_top_level_type(
                                            dynamic_type,
                                            cache_change.data_value.as_ref(),
                                        ) else {
                                            tracing::warn!(
                                                "Failed to deserialize disposed user defined data"
                                            );
                                            return false;
                                        };

                                        let Ok(instance_handle) =
                                            get_instance_handle_from_dynamic_data(&data_value)
                                        else {
                                            tracing::warn!(
                                                "Failed to get instance handle from disposed key user defined data"
                                            );
                                            return false;
                                        };
                                        instance_handle
                                    }
                                }
                            };

                        if let Some(local_sub_data) = &local_subscription_data {
                            let instance_exists = data_reader.has_instance(&change_instance_handle);
                            if !crate::dcps::dcps_domain_participant::security_methods::check_remote_datawriter_instance_access(
                                local_prefix,
                                security_enabled,
                                is_write_protected,
                                discovered_participant_list,
                                cache_change.writer_guid,
                                cache_change.kind,
                                instance_exists,
                                local_sub_data,
                                &change_instance_handle,
                                access_control_plugin.as_deref_mut(),
                                remote_handles,
                            ) {
                                return true;
                            }
                        }

                        match data_reader.add_reader_change(
                            cache_change.writer_guid,
                            cache_change.data_value,
                            cache_change.kind,
                            change_instance_handle.into(),
                            cache_change.source_timestamp.map(Into::into),
                            reception_timestamp,
                        ) {
                            Ok(AddChangeResult::Added) => {
                                tracing::info!("New change added");

                                let data_reader_on_data_available_active = data_reader
                                    .listener_mask
                                    .is_enabled(&StatusKind::DataAvailable);

                                if subscriber_listener_mask.is_enabled(&StatusKind::DataOnReaders) {
                                    if let Some(l) = &subscriber_listener_sender {
                                        let the_participant = DomainParticipantAsync::new(
                                            dcps_sender.clone(),
                                            domain_id,
                                            dp_instance_handle,
                                        );
                                        let the_subscriber =
                                            SubscriberAsync::new(subscriber_handle, the_participant);
                                        l.send(ListenerMail::DataOnReaders { the_subscriber }).ok();
                                    }
                                } else if data_reader_on_data_available_active {
                                    if let Some(l) = &data_reader.listener_sender {
                                        info!("Triggering data reader DataAvailable listener");
                                        let the_participant = DomainParticipantAsync::new(
                                            dcps_sender.clone(),
                                            domain_id,
                                            dp_instance_handle,
                                        );
                                        let the_subscriber =
                                            SubscriberAsync::new(subscriber_handle, the_participant);
                                        let the_reader = DataReaderAsync::new(
                                            data_reader_handle,
                                            the_subscriber,
                                            data_reader.topic_name.clone(),
                                            reader_type_name.clone(),
                                        );
                                        l.send(ListenerMail::DataAvailable { the_reader }).ok();
                                    }
                                }

                                subscriber_status_condition
                                    .add_communication_state(StatusKind::DataOnReaders);

                                data_reader
                                    .status_condition
                                    .add_communication_state(StatusKind::DataAvailable);
                            }
                            Ok(AddChangeResult::NotAdded) => (), // Do nothing
                            Ok(AddChangeResult::Rejected(
                                instance_handle,
                                sample_rejected_status_kind,
                            )) => {
                                tracing::info!("Change rejected");
                                data_reader.increment_sample_rejected_status(
                                    instance_handle,
                                    sample_rejected_status_kind,
                                );

                                let is_listener_enabled = data_reader
                                    .listener_mask
                                    .is_enabled(&StatusKind::SampleRejected)
                                    || subscriber_listener_mask.is_enabled(&StatusKind::SampleRejected)
                                    || dp_listener_mask.is_enabled(&StatusKind::SampleRejected);

                                if is_listener_enabled {
                                    let the_participant = DomainParticipantAsync::new(
                                        dcps_sender.clone(),
                                        domain_id,
                                        dp_instance_handle,
                                    );
                                    let the_subscriber =
                                        SubscriberAsync::new(subscriber_handle, the_participant);
                                    let the_reader = DataReaderAsync::new(
                                        data_reader_handle,
                                        the_subscriber,
                                        data_reader.topic_name.clone(),
                                        reader_type_name.clone(),
                                    );
                                    let status = data_reader.get_sample_rejected_status();

                                    if data_reader
                                        .listener_mask
                                        .is_enabled(&StatusKind::SampleRejected)
                                    {
                                        if let Some(l) = &data_reader.listener_sender {
                                            l.send(ListenerMail::SampleRejected { the_reader, status })
                                                .ok();
                                        };
                                    } else if subscriber_listener_mask
                                        .is_enabled(&StatusKind::SampleRejected)
                                    {
                                        if let Some(l) = &subscriber_listener_sender {
                                            l.send(ListenerMail::SampleRejected { status, the_reader })
                                                .ok();
                                        }
                                    } else if dp_listener_mask.is_enabled(&StatusKind::SampleRejected) {
                                        if let Some(l) = dp_listener_sender {
                                            l.send(ListenerMail::SampleRejected { status, the_reader })
                                                .ok();
                                        }
                                    }
                                }

                                data_reader
                                    .status_condition
                                    .add_communication_state(StatusKind::SampleRejected);
                            }
                            Err(_) => (),
                        }

                        true
                    };

                    if subscriber_presentation.coherent_access {
                        match subscriber_presentation.access_scope {
                            PresentationQosPolicyAccessScopeKind::Instance
                            | PresentationQosPolicyAccessScopeKind::Topic => {
                                let mut i = 0;
                                while i < data_reader.changes_len() {
                                    let Some(c) = data_reader.get_available_change(i) else {
                                        i += 1;
                                        continue;
                                    };
                                    if c.coherent_set == Some(SEQUENCENUMBER_UNKNOWN)
                                        || c.group_coherent_set == Some(SEQUENCENUMBER_UNKNOWN)
                                        || (c.data_value.is_empty()
                                            && c.coherent_set.is_none()
                                            && c.group_coherent_set.is_some())
                                    {
                                        data_reader.remove_change(i);
                                    } else {
                                        let is_complete = match c.coherent_set {
                                            Some(sn) => {
                                                let writer_guid = c.writer_guid;
                                                data_reader.available_changes_from(i + 1).any(|c| {
                                                    c.writer_guid == writer_guid
                                                        && c.coherent_set != Some(sn)
                                                })
                                            }
                                            None => true,
                                        };

                                        if is_complete {
                                            let cache_change = data_reader.remove_change(i);
                                            if !process_single_cache_change(
                                                cache_change,
                                                data_reader,
                                            ) {
                                                data_reader.clear_available_changes();
                                                break;
                                            }
                                        } else {
                                            i += 1;
                                        }
                                    }
                                }
                            }
                            PresentationQosPolicyAccessScopeKind::Group => {
                                let mut writer_finished_mask: u64 = 0;
                                let mut writer_active_coherent_set: [Option<
                                    crate::rtps::types::SequenceNumber,
                                >;
                                    64] = [None; 64];

                                let mut i = 0;
                                while i < data_reader.changes_len() {
                                    let Some(c) = data_reader.get_available_change(i) else {
                                        i += 1;
                                        continue;
                                    };
                                    if c.coherent_set == Some(SEQUENCENUMBER_UNKNOWN)
                                        || c.group_coherent_set == Some(SEQUENCENUMBER_UNKNOWN)
                                    {
                                        data_reader.remove_change(i);
                                    } else if let Some(finished) = &finished_group_coherent_set {
                                        let mw_index = data_reader
                                            .transport_reader
                                            .matched_writers()
                                            .iter()
                                            .position(|mw| {
                                                mw.remote_writer_guid() == c.writer_guid
                                            });

                                        let pub_guid = mw_index
                                            .map(|idx| {
                                                let mw = &data_reader
                                                    .transport_reader
                                                    .matched_writers()[idx];
                                                Guid::new(
                                                    c.writer_guid.prefix(),
                                                    mw.remote_group_entity_id(),
                                                )
                                            })
                                            .unwrap_or_else(|| {
                                                Guid::new(
                                                    c.writer_guid.prefix(),
                                                    crate::transport::types::ENTITYID_UNKNOWN,
                                                )
                                            });

                                        let (should_deliver, is_finished_writer_delimiter) =
                                            if pub_guid == finished.pub_guid {
                                                if let Some(group_sn) = finished.group_sn {
                                                    let should_deliver = c.group_coherent_set
                                                        == Some(group_sn)
                                                        && !c.data_value.is_empty();
                                                    let is_delimiter = c.data_value.is_empty();
                                                    (should_deliver, is_delimiter)
                                                } else if let Some(idx) =
                                                    mw_index.filter(|&idx| idx < 64)
                                                {
                                                    let is_writer_finished =
                                                        (writer_finished_mask & (1 << idx)) != 0;
                                                    if is_writer_finished {
                                                        (false, false)
                                                    } else if c.data_value.is_empty() {
                                                        writer_finished_mask |= 1 << idx;
                                                        (false, true)
                                                    } else if let Some(coherent_set) =
                                                        c.coherent_set
                                                    {
                                                        if let Some(expected_coherent_set) =
                                                            writer_active_coherent_set[idx]
                                                        {
                                                            if coherent_set == expected_coherent_set
                                                            {
                                                                (true, false)
                                                            } else {
                                                                writer_finished_mask |= 1 << idx;
                                                                (false, false)
                                                            }
                                                        } else {
                                                            writer_active_coherent_set[idx] =
                                                                Some(coherent_set);
                                                            (true, false)
                                                        }
                                                    } else {
                                                        (false, false)
                                                    }
                                                } else {
                                                    (false, false)
                                                }
                                            } else {
                                                (false, false)
                                            };

                                        if should_deliver {
                                            let cache_change = data_reader.remove_change(i);
                                            process_single_cache_change(cache_change, data_reader);
                                        } else if is_finished_writer_delimiter {
                                            data_reader.remove_change(i);
                                        } else if c.data_value.is_empty() {
                                            i += 1;
                                        } else if c.group_coherent_set.is_none()
                                            && c.coherent_set.is_none()
                                        {
                                            let cache_change = data_reader.remove_change(i);
                                            process_single_cache_change(cache_change, data_reader);
                                        } else {
                                            i += 1;
                                        }
                                    } else if c.data_value.is_empty() {
                                        i += 1;
                                    } else if c.group_coherent_set.is_none()
                                        && c.coherent_set.is_none()
                                    {
                                        let cache_change = data_reader.remove_change(i);
                                        process_single_cache_change(cache_change, data_reader);
                                    } else {
                                        i += 1;
                                    }
                                }
                            }
                        }
                    } else {
                        while let Some(cache_change) = data_reader.pop_available_change() {
                            if cache_change.coherent_set == Some(SEQUENCENUMBER_UNKNOWN)
                                || cache_change.group_coherent_set == Some(SEQUENCENUMBER_UNKNOWN)
                                || (cache_change.data_value.is_empty()
                                    && cache_change.coherent_set.is_none()
                                    && cache_change.group_coherent_set.is_some())
                            {
                                continue;
                            }
                            if !process_single_cache_change(cache_change, data_reader) {
                                data_reader.clear_available_changes();
                                break;
                            }
                        }
                    }
                }

                if finished_group_coherent_set.is_none() {
                    break;
                }
            }
        }
    }

    #[expect(clippy::too_many_arguments)]
    pub fn process_builtin_cache_changes<
        Auth: crate::security::plugins::authentication::Authentication,
        Access: crate::security::plugins::access_control::AccessControl,
        Crypto: crate::security::plugins::cryptographic::Cryptographic,
    >(
        &mut self,
        reception_timestamp: Time,
        domain_tag: String,
        transport_participant: &mut impl crate::transport::interface::RtpsParticipant,
        mut auth_plugin: Option<&mut Auth>,
        local_identity_handle: Option<&Auth::IdentityHandle>,
        mut access_control_plugin: Option<&mut Access>,
        local_permissions_handle: Option<&Access::PermissionsHandle>,
        remote_handles: &mut Vec<RemoteParticipantSecurityHandles<Auth, Access>>,
        mut crypto_plugin: Option<&mut Crypto>,
        crypto_handles: &mut crate::dcps::dcps_domain_participant::crypto_methods::CryptoHandles<
            Crypto,
        >,
    ) {
        // 1. SPDP Participant Reader
        let changes = &mut self
            .domain_participant
            .builtin_subscriber
            .dcps_participant_reader
            .changes;
        if changes.len() > 1 {
            changes.reverse();
        }
        while let Some(cache_change) = self
            .domain_participant
            .builtin_subscriber
            .dcps_participant_reader
            .changes
            .pop()
        {
            if cache_change.kind == ChangeKind::Alive && cache_change.data_value.as_ref().len() >= 4
            {
                if let Ok(discovered_participant_data) =
                    SpdpDiscoveredParticipantData::from_bytes(cache_change.data_value.as_ref())
                {
                    let instance_handle = InstanceHandle::new(
                        discovered_participant_data.dds_participant_data.key.value,
                    );
                    if !self.is_remote_participant_authenticated_by_handle(&instance_handle)
                        && self.add_discovered_participant(
                            &discovered_participant_data,
                            reception_timestamp,
                            domain_tag.clone(),
                            transport_participant,
                            auth_plugin.as_deref_mut(),
                            local_identity_handle,
                            access_control_plugin.as_deref_mut(),
                            remote_handles,
                            crypto_plugin.as_deref_mut(),
                            crypto_handles,
                        )
                    {
                        self.domain_participant
                            .builtin_subscriber
                            .dcps_participant_reader
                            .add_reader_change(
                                cache_change.writer_guid,
                                cache_change.data_value,
                                cache_change.kind,
                                instance_handle.into(),
                                cache_change.source_timestamp.map(Into::into),
                                reception_timestamp,
                            )
                            .ok();
                    }
                }
            } else {
                let instance_handle =
                    InstanceHandle::new(cache_change.instance_handle.unwrap_or_default());
                if !self.is_remote_participant_authenticated_by_handle(&instance_handle)
                    && self.remove_discovered_participant(&instance_handle, reception_timestamp)
                {
                    let prefix = Guid::from(<[u8; 16]>::from(instance_handle)).prefix();
                    crate::dcps::dcps_domain_participant::security_methods::remove_remote_handles(
                        remote_handles,
                        prefix,
                    );
                    if let Some(crypto) = crypto_plugin.as_deref_mut() {
                        self.unregister_remote_participant_crypto(prefix, crypto, crypto_handles);
                    }
                    self.domain_participant
                        .builtin_subscriber
                        .dcps_participant_reader
                        .add_reader_change(
                            cache_change.writer_guid,
                            cache_change.data_value,
                            cache_change.kind,
                            instance_handle.into(),
                            cache_change.source_timestamp.map(Into::into),
                            reception_timestamp,
                        )
                        .ok();
                }
            }
        }

        // 1b. SPDP Participant Secure Reader
        while let Some(cache_change) = self
            .domain_participant
            .builtin_subscriber
            .dcps_participant_secure_reader
            .as_mut()
            .and_then(|r| r.pop_available_change())
        {
            if cache_change.kind == ChangeKind::Alive && cache_change.data_value.as_ref().len() >= 4
            {
                if let Ok(discovered_secure) = SpdpDiscoveredParticipantDataSecure::from_bytes(
                    cache_change.data_value.as_ref(),
                ) {
                    let instance_handle = InstanceHandle::new(
                        discovered_secure.dds_participant_data.parent.key.value,
                    );
                    let spdp_data = SpdpDiscoveredParticipantData {
                        dds_participant_data: discovered_secure.dds_participant_data.parent,
                        participant_proxy: discovered_secure.participant_proxy,
                        lease_duration: discovered_secure.lease_duration,
                        discovered_participant_list: discovered_secure.discovered_participant_list,
                    };
                    if self.add_discovered_participant(
                        &spdp_data,
                        reception_timestamp,
                        domain_tag.clone(),
                        transport_participant,
                        auth_plugin.as_deref_mut(),
                        local_identity_handle,
                        access_control_plugin.as_deref_mut(),
                        remote_handles,
                        crypto_plugin.as_deref_mut(),
                        crypto_handles,
                    ) {
                        if let Some(secure_reader) = &mut self
                            .domain_participant
                            .builtin_subscriber
                            .dcps_participant_secure_reader
                        {
                            secure_reader
                                .add_reader_change(
                                    cache_change.writer_guid,
                                    cache_change.data_value,
                                    cache_change.kind,
                                    instance_handle.into(),
                                    cache_change.source_timestamp.map(Into::into),
                                    reception_timestamp,
                                )
                                .ok();
                        }
                    }
                }
            } else {
                let instance_handle =
                    InstanceHandle::new(cache_change.instance_handle.unwrap_or_default());
                if self.remove_discovered_participant(&instance_handle, reception_timestamp) {
                    let prefix = Guid::from(<[u8; 16]>::from(instance_handle)).prefix();
                    crate::dcps::dcps_domain_participant::security_methods::remove_remote_handles(
                        remote_handles,
                        prefix,
                    );
                    if let Some(crypto) = crypto_plugin.as_deref_mut() {
                        self.unregister_remote_participant_crypto(prefix, crypto, crypto_handles);
                    }
                    if let Some(secure_reader) = &mut self
                        .domain_participant
                        .builtin_subscriber
                        .dcps_participant_secure_reader
                    {
                        secure_reader
                            .add_reader_change(
                                cache_change.writer_guid,
                                cache_change.data_value,
                                cache_change.kind,
                                instance_handle.into(),
                                cache_change.source_timestamp.map(Into::into),
                                reception_timestamp,
                            )
                            .ok();
                    }
                }
            }
        }

        // 2. SEDP Topics Reader
        while let Some(cache_change) = self
            .domain_participant
            .builtin_subscriber
            .dcps_topic_reader
            .pop_available_change()
        {
            if let Some(matched_participant) = self
                .domain_participant
                .discovered_participant_list
                .iter_mut()
                .find(|x| x.guid_prefix == cache_change.writer_guid.prefix())
            {
                matched_participant.last_communication_timestamp = reception_timestamp;
            }

            if cache_change.kind == ChangeKind::Alive
                || cache_change.kind == ChangeKind::AliveFiltered
            {
                if let Ok(discovered_topic_data) =
                    DiscoveredTopicData::from_bytes(cache_change.data_value.as_ref())
                {
                    if !self.check_remote_topic_access(
                        cache_change.writer_guid.prefix(),
                        &discovered_topic_data.topic_builtin_topic_data,
                        access_control_plugin.as_deref_mut(),
                        remote_handles,
                    ) {
                        continue;
                    }
                    let instance_handle = InstanceHandle::new(
                        discovered_topic_data.topic_builtin_topic_data.key.value,
                    );
                    let topic_name =
                        String::from(discovered_topic_data.topic_builtin_topic_data.name());
                    self.domain_participant
                        .add_discovered_topic(discovered_topic_data.topic_builtin_topic_data);
                    if self
                        .domain_participant
                        .ignored_topics
                        .contains(&instance_handle)
                        || self.domain_participant.is_topic_ignored(&topic_name)
                    {
                        self.remove_discovered_topic_endpoints(&topic_name, reception_timestamp);
                        continue;
                    }
                    self.domain_participant
                        .builtin_subscriber
                        .dcps_topic_reader
                        .add_reader_change(
                            cache_change.writer_guid,
                            cache_change.data_value,
                            cache_change.kind,
                            instance_handle.into(),
                            cache_change.source_timestamp.map(Into::into),
                            reception_timestamp,
                        )
                        .ok();
                }
            }
        }

        // 3. SEDP Publications Reader & Publications Secure Reader
        while let Some(cache_change) = self
            .domain_participant
            .builtin_subscriber
            .dcps_publication_reader
            .pop_available_change()
        {
            if let Some(instance_handle) = self.process_sedp_writer_change(
                &cache_change,
                reception_timestamp,
                false,
                access_control_plugin.as_deref_mut(),
                remote_handles,
            ) {
                if cache_change.kind != ChangeKind::Alive
                    && cache_change.kind != ChangeKind::AliveFiltered
                {
                    if let Some(crypto) = crypto_plugin.as_deref_mut() {
                        Self::unregister_matched_user_datawriter_crypto(
                            None,
                            Guid::from(<[u8; 16]>::from(instance_handle)),
                            crypto,
                            crypto_handles,
                        );
                    }
                }
                self.domain_participant
                    .builtin_subscriber
                    .dcps_publication_reader
                    .add_reader_change(
                        cache_change.writer_guid,
                        cache_change.data_value,
                        cache_change.kind,
                        instance_handle.into(),
                        cache_change.source_timestamp.map(Into::into),
                        reception_timestamp,
                    )
                    .ok();
            }
        }
        while let Some(cache_change) = self
            .domain_participant
            .builtin_subscriber
            .dcps_publications_secure_reader
            .as_mut()
            .and_then(|r| r.pop_available_change())
        {
            if let Some(instance_handle) = self.process_sedp_writer_change(
                &cache_change,
                reception_timestamp,
                true,
                access_control_plugin.as_deref_mut(),
                remote_handles,
            ) {
                if cache_change.kind != ChangeKind::Alive
                    && cache_change.kind != ChangeKind::AliveFiltered
                {
                    if let Some(crypto) = crypto_plugin.as_deref_mut() {
                        Self::unregister_matched_user_datawriter_crypto(
                            None,
                            Guid::from(<[u8; 16]>::from(instance_handle)),
                            crypto,
                            crypto_handles,
                        );
                    }
                }
                if let Some(dr) = &mut self
                    .domain_participant
                    .builtin_subscriber
                    .dcps_publications_secure_reader
                {
                    dr.add_reader_change(
                        cache_change.writer_guid,
                        cache_change.data_value,
                        cache_change.kind,
                        instance_handle.into(),
                        cache_change.source_timestamp.map(Into::into),
                        reception_timestamp,
                    )
                    .ok();
                }
            }
        }
        self.process_discovered_writers(
            reception_timestamp,
            transport_participant,
            access_control_plugin.as_deref_mut(),
            local_permissions_handle,
            remote_handles,
            crypto_plugin.as_deref_mut(),
            crypto_handles,
        );

        // 4. SEDP Subscriptions Reader & Subscriptions Secure Reader
        while let Some(cache_change) = self
            .domain_participant
            .builtin_subscriber
            .dcps_subscription_reader
            .pop_available_change()
        {
            if let Some(instance_handle) = self.process_sedp_reader_change(
                &cache_change,
                reception_timestamp,
                false,
                access_control_plugin.as_deref_mut(),
                remote_handles,
            ) {
                if cache_change.kind != ChangeKind::Alive
                    && cache_change.kind != ChangeKind::AliveFiltered
                {
                    if let Some(crypto) = crypto_plugin.as_deref_mut() {
                        Self::unregister_matched_user_datareader_crypto(
                            None,
                            Guid::from(<[u8; 16]>::from(instance_handle)),
                            crypto,
                            crypto_handles,
                        );
                    }
                }
                self.domain_participant
                    .builtin_subscriber
                    .dcps_subscription_reader
                    .add_reader_change(
                        cache_change.writer_guid,
                        cache_change.data_value,
                        cache_change.kind,
                        instance_handle.into(),
                        cache_change.source_timestamp.map(Into::into),
                        reception_timestamp,
                    )
                    .ok();
            }
        }
        while let Some(cache_change) = self
            .domain_participant
            .builtin_subscriber
            .dcps_subscriptions_secure_reader
            .as_mut()
            .and_then(|r| r.pop_available_change())
        {
            if let Some(instance_handle) = self.process_sedp_reader_change(
                &cache_change,
                reception_timestamp,
                true,
                access_control_plugin.as_deref_mut(),
                remote_handles,
            ) {
                if cache_change.kind != ChangeKind::Alive
                    && cache_change.kind != ChangeKind::AliveFiltered
                {
                    if let Some(crypto) = crypto_plugin.as_deref_mut() {
                        Self::unregister_matched_user_datareader_crypto(
                            None,
                            Guid::from(<[u8; 16]>::from(instance_handle)),
                            crypto,
                            crypto_handles,
                        );
                    }
                }
                if let Some(dr) = &mut self
                    .domain_participant
                    .builtin_subscriber
                    .dcps_subscriptions_secure_reader
                {
                    dr.add_reader_change(
                        cache_change.writer_guid,
                        cache_change.data_value,
                        cache_change.kind,
                        instance_handle.into(),
                        cache_change.source_timestamp.map(Into::into),
                        reception_timestamp,
                    )
                    .ok();
                }
            }
        }
        self.process_discovered_readers(
            reception_timestamp,
            transport_participant,
            access_control_plugin.as_deref_mut(),
            local_permissions_handle,
            remote_handles,
            crypto_plugin.as_deref_mut(),
            crypto_handles,
        );

        // 5. TypeLookup Request Reader (non-secure and secure)
        while let Some(cache_change) = self
            .domain_participant
            .builtin_subscriber
            .type_lookup_request_reader
            .pop_available_change()
        {
            if let Some(type_lookup_request) = deserialize_top_level_type(
                TypeLookupRequest::TYPE,
                cache_change.data_value.as_ref(),
            )
            .ok()
            .and_then(|mut d| TypeLookupRequest::create_sample(&mut d))
            {
                self.handle_type_lookup_request(
                    type_lookup_request,
                    reception_timestamp,
                    false,
                    transport_participant,
                );
            }
        }
        while let Some(cache_change) = self
            .domain_participant
            .builtin_subscriber
            .type_lookup_request_secure_reader
            .as_mut()
            .and_then(|r| r.pop_available_change())
        {
            if let Some(type_lookup_request) = deserialize_top_level_type(
                TypeLookupRequest::TYPE,
                cache_change.data_value.as_ref(),
            )
            .ok()
            .and_then(|mut d| TypeLookupRequest::create_sample(&mut d))
            {
                self.handle_type_lookup_request(
                    type_lookup_request,
                    reception_timestamp,
                    true,
                    transport_participant,
                );
            }
        }

        // 6. TypeLookup Reply Reader (non-secure and secure)
        let mut type_lookup_reply_received = false;
        while let Some(cache_change) = self
            .domain_participant
            .builtin_subscriber
            .type_lookup_reply_reader
            .pop_available_change()
        {
            if let Some(type_lookup_reply) =
                deserialize_top_level_type(TypeLookupReply::TYPE, cache_change.data_value.as_ref())
                    .ok()
                    .and_then(|mut d| TypeLookupReply::create_sample(&mut d))
            {
                if self.handle_type_lookup_reply(type_lookup_reply, reception_timestamp) {
                    type_lookup_reply_received = true;
                }
            }
        }
        while let Some(cache_change) = self
            .domain_participant
            .builtin_subscriber
            .type_lookup_reply_secure_reader
            .as_mut()
            .and_then(|r| r.pop_available_change())
        {
            if let Some(type_lookup_reply) =
                deserialize_top_level_type(TypeLookupReply::TYPE, cache_change.data_value.as_ref())
                    .ok()
                    .and_then(|mut d| TypeLookupReply::create_sample(&mut d))
            {
                if self.handle_type_lookup_reply(type_lookup_reply, reception_timestamp) {
                    type_lookup_reply_received = true;
                }
            }
        }
        if type_lookup_reply_received {
            self.process_discovered_readers(
                reception_timestamp,
                transport_participant,
                access_control_plugin.as_deref_mut(),
                local_permissions_handle,
                remote_handles,
                crypto_plugin.as_deref_mut(),
                crypto_handles,
            );
            self.process_discovered_writers(
                reception_timestamp,
                transport_participant,
                access_control_plugin.as_deref_mut(),
                local_permissions_handle,
                remote_handles,
                crypto_plugin.as_deref_mut(),
                crypto_handles,
            );
        }

        // 7. Participant Message Reader & Secure Participant Message Reader (Liveliness)
        while let Some(cache_change) = self
            .domain_participant
            .builtin_subscriber
            .participant_message_reader
            .pop_available_change()
        {
            if let Some(instance_handle) =
                self.process_participant_message_change(&cache_change, reception_timestamp)
            {
                self.domain_participant
                    .builtin_subscriber
                    .participant_message_reader
                    .add_reader_change(
                        cache_change.writer_guid,
                        cache_change.data_value,
                        cache_change.kind,
                        instance_handle.into(),
                        cache_change.source_timestamp.map(Into::into),
                        reception_timestamp,
                    )
                    .ok();
            }
        }
        while let Some(cache_change) = self
            .domain_participant
            .builtin_subscriber
            .participant_message_secure_reader
            .as_mut()
            .and_then(|r| r.pop_available_change())
        {
            if let Some(instance_handle) =
                self.process_participant_message_change(&cache_change, reception_timestamp)
            {
                if let Some(dr) = &mut self
                    .domain_participant
                    .builtin_subscriber
                    .participant_message_secure_reader
                {
                    dr.add_reader_change(
                        cache_change.writer_guid,
                        cache_change.data_value,
                        cache_change.kind,
                        instance_handle.into(),
                        cache_change.source_timestamp.map(Into::into),
                        reception_timestamp,
                    )
                    .ok();
                }
            }
        }

        // 8. Participant Stateless & Volatile Secure Generic Message Readers
        if let Some(dr) = &mut self
            .domain_participant
            .builtin_subscriber
            .participant_stateless_message_reader
        {
            let changes = &mut dr.changes;
            if changes.len() > 1 {
                changes.reverse();
            }
        }
        while let Some(cache_change) = self
            .domain_participant
            .builtin_subscriber
            .participant_stateless_message_reader
            .as_mut()
            .and_then(|r| r.changes.pop())
        {
            if let Some(matched_participant) = self
                .domain_participant
                .discovered_participant_list
                .iter_mut()
                .find(|x| x.guid_prefix == cache_change.writer_guid.prefix())
            {
                matched_participant.last_communication_timestamp = reception_timestamp;
            }
            if let Some(msg) = deserialize_top_level_type(
                ParticipantGenericMessage::TYPE,
                cache_change.data_value.as_ref(),
            )
            .ok()
            .and_then(|mut d| ParticipantGenericMessage::create_sample(&mut d))
            {
                if let Some(dr) = &mut self
                    .domain_participant
                    .builtin_subscriber
                    .participant_stateless_message_reader
                {
                    dr.add_reader_change(
                        cache_change.writer_guid,
                        cache_change.data_value,
                        cache_change.kind,
                        InstanceHandle::default().into(),
                        cache_change.source_timestamp.map(Into::into),
                        reception_timestamp,
                    )
                    .ok();
                }
                self.handle_stateless_security_message(
                    &msg,
                    reception_timestamp,
                    transport_participant,
                    auth_plugin.as_deref_mut(),
                    local_identity_handle,
                    access_control_plugin.as_deref_mut(),
                    remote_handles,
                    crypto_plugin.as_deref_mut(),
                    crypto_handles,
                );
            }
        }

        while let Some(cache_change) = self
            .domain_participant
            .builtin_subscriber
            .participant_volatile_message_secure_reader
            .as_mut()
            .and_then(|r| r.pop_available_change())
        {
            if let Some(matched_participant) = self
                .domain_participant
                .discovered_participant_list
                .iter_mut()
                .find(|x| x.guid_prefix == cache_change.writer_guid.prefix())
            {
                matched_participant.last_communication_timestamp = reception_timestamp;
            }
            if let Some(msg) = deserialize_top_level_type(
                ParticipantGenericMessage::TYPE,
                cache_change.data_value.as_ref(),
            )
            .ok()
            .and_then(|mut d| ParticipantGenericMessage::create_sample(&mut d))
            {
                if let Some(dr) = &mut self
                    .domain_participant
                    .builtin_subscriber
                    .participant_volatile_message_secure_reader
                {
                    dr.add_reader_change(
                        cache_change.writer_guid,
                        cache_change.data_value,
                        cache_change.kind,
                        InstanceHandle::default().into(),
                        cache_change.source_timestamp.map(Into::into),
                        reception_timestamp,
                    )
                    .ok();
                }
                if let Some(crypto) = crypto_plugin.as_deref_mut() {
                    self.handle_volatile_security_message(msg, crypto, crypto_handles);
                }
            }
        }
    }

    fn process_participant_message_change(
        &mut self,
        cache_change: &CacheChangeRead,
        reception_timestamp: Time,
    ) -> Option<InstanceHandle> {
        if let Some(matched_participant) = self
            .domain_participant
            .discovered_participant_list
            .iter_mut()
            .find(|x| x.guid_prefix == cache_change.writer_guid.prefix())
        {
            matched_participant.last_communication_timestamp = reception_timestamp;
        }
        if cache_change.kind == ChangeKind::Alive || cache_change.kind == ChangeKind::AliveFiltered
        {
            let dynamic_data = deserialize_top_level_type(
                ParticipantMessageData::TYPE,
                cache_change.data_value.as_ref(),
            )
            .ok()?;
            get_instance_handle_from_dynamic_data(&dynamic_data).ok()
        } else {
            Some(InstanceHandle::new(
                cache_change.instance_handle.unwrap_or_default(),
            ))
        }
    }

    fn process_sedp_writer_change<
        Auth: crate::security::plugins::authentication::Authentication,
        Access: crate::security::plugins::access_control::AccessControl,
    >(
        &mut self,
        cache_change: &CacheChangeRead,
        reception_timestamp: Time,
        is_secure: bool,
        access_control_plugin: Option<&mut Access>,
        remote_handles: &[RemoteParticipantSecurityHandles<Auth, Access>],
    ) -> Option<InstanceHandle> {
        if let Some(matched_participant) = self
            .domain_participant
            .discovered_participant_list
            .iter_mut()
            .find(|x| x.guid_prefix == cache_change.writer_guid.prefix())
        {
            matched_participant.last_communication_timestamp = reception_timestamp;
        }

        if cache_change.kind == ChangeKind::Alive || cache_change.kind == ChangeKind::AliveFiltered
        {
            let discovered_writer_data = if is_secure {
                DiscoveredWriterDataSecure::from_bytes(cache_change.data_value.as_ref())
                    .ok()
                    .map(|secure| DiscoveredWriterData {
                        dds_publication_data: secure.dds_publication_data.parent,
                        writer_proxy: secure.writer_proxy,
                    })?
            } else {
                DiscoveredWriterData::from_bytes(cache_change.data_value.as_ref()).ok()?
            };

            let publication_builtin_topic_data = &discovered_writer_data.dds_publication_data;
            let instance_handle = InstanceHandle::new(publication_builtin_topic_data.key().value);
            if self
                .domain_participant
                .ignored_publications
                .contains(&instance_handle)
                || self
                    .domain_participant
                    .is_topic_ignored(publication_builtin_topic_data.topic_name())
            {
                return None;
            }
            if !self
                .domain_participant
                .discovered_topic_list
                .iter()
                .any(|x| x.name.value == publication_builtin_topic_data.topic_name())
            {
                let writer_topic = TopicBuiltinTopicData {
                    key: BuiltInTopicKey::default(),
                    name: publication_builtin_topic_data.topic_name.clone(),
                    type_name: publication_builtin_topic_data.type_name.clone(),
                    type_information: publication_builtin_topic_data.type_information.clone(),
                    durability: publication_builtin_topic_data.durability().clone(),
                    deadline: publication_builtin_topic_data.deadline().clone(),
                    latency_budget: publication_builtin_topic_data.latency_budget().clone(),
                    liveliness: publication_builtin_topic_data.liveliness().clone(),
                    reliability: publication_builtin_topic_data.reliability().clone(),
                    transport_priority: TransportPriorityQosPolicy::default(),
                    lifespan: publication_builtin_topic_data.lifespan().clone(),
                    destination_order: publication_builtin_topic_data.destination_order().clone(),
                    history: HistoryQosPolicy::default(),
                    resource_limits: ResourceLimitsQosPolicy::default(),
                    ownership: publication_builtin_topic_data.ownership().clone(),
                    topic_data: publication_builtin_topic_data.topic_data().clone(),
                    representation: publication_builtin_topic_data.representation().clone(),
                };
                if self.check_remote_topic_access(
                    cache_change.writer_guid.prefix(),
                    &writer_topic,
                    access_control_plugin,
                    remote_handles,
                ) {
                    self.domain_participant.add_discovered_topic(writer_topic);
                }
            }

            self.domain_participant
                .add_discovered_writer(discovered_writer_data);
            Some(instance_handle)
        } else {
            let instance_handle =
                InstanceHandle::new(cache_change.instance_handle.unwrap_or_default());
            self.domain_participant
                .remove_discovered_writer(&instance_handle);

            for subscriber in &mut self.domain_participant.user_defined_subscriber_list {
                let (subscriber_status_condition, data_reader_list) = (
                    &mut subscriber.status_condition,
                    &mut subscriber.data_reader_list,
                );
                for data_reader in data_reader_list {
                    if data_reader
                        .matched_publication_list
                        .iter()
                        .any(|x| &x.key().value == instance_handle.as_ref())
                    {
                        data_reader
                            .remove_matched_publication(&instance_handle, reception_timestamp);
                        subscriber_status_condition
                            .add_communication_state(StatusKind::DataOnReaders);
                    }
                }
            }
            Some(instance_handle)
        }
    }

    fn process_sedp_reader_change<
        Auth: crate::security::plugins::authentication::Authentication,
        Access: crate::security::plugins::access_control::AccessControl,
    >(
        &mut self,
        cache_change: &CacheChangeRead,
        reception_timestamp: Time,
        is_secure: bool,
        access_control_plugin: Option<&mut Access>,
        remote_handles: &[RemoteParticipantSecurityHandles<Auth, Access>],
    ) -> Option<InstanceHandle> {
        if let Some(matched_participant) = self
            .domain_participant
            .discovered_participant_list
            .iter_mut()
            .find(|x| x.guid_prefix == cache_change.writer_guid.prefix())
        {
            matched_participant.last_communication_timestamp = reception_timestamp;
        }

        if cache_change.kind == ChangeKind::Alive || cache_change.kind == ChangeKind::AliveFiltered
        {
            let discovered_reader_data = if is_secure {
                DiscoveredReaderDataSecure::from_bytes(cache_change.data_value.as_ref())
                    .ok()
                    .map(|secure| DiscoveredReaderData {
                        dds_subscription_data: secure.dds_subscription_data.parent,
                        reader_proxy: secure.reader_proxy,
                    })?
            } else {
                DiscoveredReaderData::from_bytes(cache_change.data_value.as_ref()).ok()?
            };

            let instance_handle =
                InstanceHandle::new(discovered_reader_data.dds_subscription_data.key().value);
            if self
                .domain_participant
                .ignored_subscriptions
                .contains(&instance_handle)
                || self
                    .domain_participant
                    .is_topic_ignored(discovered_reader_data.dds_subscription_data.topic_name())
            {
                return None;
            }
            if !self
                .domain_participant
                .discovered_topic_list
                .iter()
                .any(|x| x.name.value == discovered_reader_data.dds_subscription_data.topic_name())
            {
                let reader_topic = TopicBuiltinTopicData {
                    key: BuiltInTopicKey::default(),
                    name: discovered_reader_data
                        .dds_subscription_data
                        .topic_name
                        .clone(),
                    type_name: discovered_reader_data
                        .dds_subscription_data
                        .type_name
                        .clone(),
                    type_information: discovered_reader_data
                        .dds_subscription_data
                        .type_information
                        .clone(),
                    topic_data: discovered_reader_data
                        .dds_subscription_data
                        .topic_data()
                        .clone(),
                    durability: discovered_reader_data
                        .dds_subscription_data
                        .durability()
                        .clone(),
                    deadline: discovered_reader_data
                        .dds_subscription_data
                        .deadline()
                        .clone(),
                    latency_budget: discovered_reader_data
                        .dds_subscription_data
                        .latency_budget()
                        .clone(),
                    liveliness: discovered_reader_data
                        .dds_subscription_data
                        .liveliness()
                        .clone(),
                    reliability: discovered_reader_data
                        .dds_subscription_data
                        .reliability()
                        .clone(),
                    destination_order: discovered_reader_data
                        .dds_subscription_data
                        .destination_order()
                        .clone(),
                    history: HistoryQosPolicy::default(),
                    resource_limits: ResourceLimitsQosPolicy::default(),
                    transport_priority: TransportPriorityQosPolicy::default(),
                    lifespan: LifespanQosPolicy::default(),
                    ownership: discovered_reader_data
                        .dds_subscription_data
                        .ownership()
                        .clone(),
                    representation: discovered_reader_data
                        .dds_subscription_data
                        .representation()
                        .clone(),
                };
                if self.check_remote_topic_access(
                    cache_change.writer_guid.prefix(),
                    &reader_topic,
                    access_control_plugin,
                    remote_handles,
                ) {
                    self.domain_participant.add_discovered_topic(reader_topic);
                }
            }

            self.domain_participant
                .add_discovered_reader(discovered_reader_data);
            Some(instance_handle)
        } else {
            let instance_handle =
                InstanceHandle::new(cache_change.instance_handle.unwrap_or_default());
            self.domain_participant
                .remove_discovered_reader(&instance_handle);

            let mut handle_list = Vec::new();
            for publisher in &self.domain_participant.user_defined_publisher_list {
                for data_writer in publisher.data_writer_list.iter() {
                    handle_list.push((publisher.instance_handle, data_writer.instance_handle));
                }
            }

            for (publisher_handle, data_writer_handle) in handle_list {
                self.remove_discovered_reader(
                    instance_handle,
                    publisher_handle,
                    data_writer_handle,
                );
            }
            Some(instance_handle)
        }
    }

    #[tracing::instrument(skip(self, data_message, crypto_plugin, crypto_handles))]
    pub fn handle_data_secure<Crypto: Cryptographic>(
        &mut self,
        data_message: &[u8],
        now: Time,
        mut crypto_plugin: Option<&mut Crypto>,
        crypto_handles: &super::crypto_methods::CryptoHandles<Crypto>,
    ) {
        let Ok(initial_rtps_message) = RtpsMessageRead::try_from(data_message) else {
            return;
        };
        let header_guid_prefix = initial_rtps_message.header().guid_prefix();

        let (decoded_rtps_bytes, was_rtps_protected) =
            match initial_rtps_message.submessages().next() {
                Some(RtpsSubmessageReadKind::SecureRTPSPrefix(srtps_prefix)) => {
                    let Some(crypto) = crypto_plugin.as_deref_mut() else {
                        // Protected RTPS message cannot be decoded without a crypto plugin.
                        return;
                    };
                    match super::crypto_methods::decode_rtps_message_if_protected(
                        data_message,
                        header_guid_prefix,
                        srtps_prefix.pre_shared_key_flag(),
                        crypto,
                        crypto_handles,
                    ) {
                        Ok(Some(plain_bytes)) => (Some(plain_bytes), true),
                        _ => return,
                    }
                }
                _ => (None, false),
            };

        let working_message = decoded_rtps_bytes.as_deref().unwrap_or(data_message);
        let Ok(rtps_message) = RtpsMessageRead::try_from(working_message) else {
            return;
        };

        if let Some(matched_participant) = self
            .domain_participant
            .discovered_participant_list
            .iter_mut()
            .find(|x| x.guid_prefix == rtps_message.header().guid_prefix())
        {
            matched_participant.last_communication_timestamp = now;
        }

        let submessages_data = rtps_message.submessages_data();
        let mut message_receiver = MessageReceiver::new(&rtps_message);

        while let Some((submessage, raw_submessage)) = message_receiver.next_with_raw() {
            match &submessage {
                RtpsSubmessageReadKind::SecurePrefix(_) => {
                    let tail_len = raw_submessage.len() + message_receiver.remaining_bytes().len();
                    let start = submessages_data.len().saturating_sub(tail_len);
                    let Some((group, _rest)) =
                        crate::rtps_messages::overall_structure::extract_secure_submessage_group(
                            &submessages_data[start..],
                        )
                    else {
                        continue;
                    };
                    let consumed_after_prefix = group.len().saturating_sub(raw_submessage.len());
                    message_receiver.skip_bytes(consumed_after_prefix);

                    let Some(crypto) = crypto_plugin.as_deref_mut() else {
                        continue;
                    };
                    let Some(decoded_bytes) = super::crypto_methods::decode_secure_submessage_group(
                        group,
                        message_receiver.source_guid_prefix(),
                        crypto,
                        crypto_handles,
                    ) else {
                        continue;
                    };
                    for plain_submsg in
                        crate::rtps_messages::overall_structure::Submessages::new(&decoded_bytes)
                    {
                        self.dispatch_submessage_secure(
                            &message_receiver,
                            &plain_submsg,
                            was_rtps_protected,
                            true,
                            crypto_plugin.as_deref_mut(),
                            crypto_handles,
                        );
                    }
                }
                RtpsSubmessageReadKind::SecureBody(_)
                | RtpsSubmessageReadKind::SecurePostfix(_)
                | RtpsSubmessageReadKind::SecureRTPSPrefix(_)
                | RtpsSubmessageReadKind::SecureRTPSPostfix(_) => {}
                _ => {
                    self.dispatch_submessage_secure(
                        &message_receiver,
                        &submessage,
                        was_rtps_protected,
                        false,
                        crypto_plugin.as_deref_mut(),
                        crypto_handles,
                    );
                }
            }
        }
    }

    fn dispatch_submessage_secure<Crypto: Cryptographic>(
        &mut self,
        message_receiver: &MessageReceiver<'_>,
        submessage: &RtpsSubmessageReadKind<'_>,
        was_rtps_protected: bool,
        was_submessage_protected: bool,
        mut crypto_plugin: Option<&mut Crypto>,
        crypto_handles: &super::crypto_methods::CryptoHandles<Crypto>,
    ) {
        match submessage {
            RtpsSubmessageReadKind::Data(data_submessage) => {
                self.handle_data_submessage_secure(
                    message_receiver,
                    data_submessage,
                    was_rtps_protected,
                    was_submessage_protected,
                    crypto_plugin.as_deref_mut(),
                    crypto_handles,
                );
            }
            RtpsSubmessageReadKind::DataFrag(data_frag_submessage) => {
                self.handle_data_frag_submessage_secure(
                    message_receiver,
                    data_frag_submessage,
                    was_rtps_protected,
                    was_submessage_protected,
                    crypto_plugin,
                    crypto_handles,
                );
            }
            RtpsSubmessageReadKind::Gap(gap_submessage) => {
                self.handle_gap_submessage_secure(
                    message_receiver,
                    gap_submessage,
                    was_rtps_protected,
                    was_submessage_protected,
                );
            }
            RtpsSubmessageReadKind::Heartbeat(heartbeat_submessage) => {
                self.handle_heartbeat_submessage_secure(
                    message_receiver,
                    heartbeat_submessage,
                    was_rtps_protected,
                    was_submessage_protected,
                );
            }
            RtpsSubmessageReadKind::HeartbeatFrag(heartbeat_frag_submessage) => {
                let participant_config = self
                    .security_info
                    .as_ref()
                    .map(|s| &s.participant_security_config);
                for dr in self
                    .domain_participant
                    .user_defined_subscriber_list
                    .iter_mut()
                    .flat_map(|s| s.data_reader_list.iter_mut())
                {
                    let reader_eid = dr.transport_reader.guid().entity_id();
                    if !rtps_protection_ok(participant_config, reader_eid, was_rtps_protected) {
                        continue;
                    }
                    let requires_submsg = dr
                        .security_config
                        .as_ref()
                        .is_some_and(|c| c.is_submessage_protected);
                    if requires_submsg && !was_submessage_protected {
                        continue;
                    }
                    let writer_guid = Guid::new(
                        message_receiver.source_guid_prefix(),
                        heartbeat_frag_submessage.writer_id(),
                    );
                    if let Some(writer_proxy) =
                        dr.transport_reader.matched_writer_lookup(writer_guid)
                    {
                        if writer_proxy.last_received_heartbeat_frag_count()
                            < heartbeat_frag_submessage.count()
                        {
                            writer_proxy.set_last_received_heartbeat_frag_count(
                                heartbeat_frag_submessage.count(),
                            );
                            writer_proxy.set_must_send_acknacks(true);
                        }
                    }
                }
                for dr in self
                    .domain_participant
                    .builtin_subscriber
                    .stateful_data_reader_list_mut()
                {
                    let reader_eid = dr.transport_reader.guid().entity_id();
                    if !rtps_protection_ok(participant_config, reader_eid, was_rtps_protected) {
                        continue;
                    }
                    let requires_submsg = participant_config.is_some_and(|cfg| {
                        super::crypto_methods::is_builtin_submessage_protected(reader_eid, cfg)
                    });
                    if requires_submsg && !was_submessage_protected {
                        continue;
                    }
                    let writer_guid = Guid::new(
                        message_receiver.source_guid_prefix(),
                        heartbeat_frag_submessage.writer_id(),
                    );
                    if let Some(writer_proxy) =
                        dr.transport_reader.matched_writer_lookup(writer_guid)
                    {
                        if writer_proxy.last_received_heartbeat_frag_count()
                            < heartbeat_frag_submessage.count()
                        {
                            writer_proxy.set_last_received_heartbeat_frag_count(
                                heartbeat_frag_submessage.count(),
                            );
                            writer_proxy.set_must_send_acknacks(true);
                        }
                    }
                }
            }
            RtpsSubmessageReadKind::AckNack(ack_nack_submessage) => {
                let participant_config = self
                    .security_info
                    .as_ref()
                    .map(|s| &s.participant_security_config);
                for dw in self
                    .domain_participant
                    .user_defined_publisher_list
                    .iter_mut()
                    .flat_map(|p| p.data_writer_list.iter_mut())
                {
                    let writer_eid = dw.transport_writer.guid().entity_id();
                    if !rtps_protection_ok(participant_config, writer_eid, was_rtps_protected) {
                        continue;
                    }
                    let requires_submsg = dw
                        .security_config
                        .as_ref()
                        .is_some_and(|c| c.is_submessage_protected);
                    if requires_submsg && !was_submessage_protected {
                        continue;
                    }
                    if dw
                        .transport_writer
                        .on_acknack_submessage_received(
                            ack_nack_submessage,
                            message_receiver.source_guid_prefix(),
                        )
                        .is_some()
                    {
                        if let Some(x) = dw.acknowledgement_notification.take() {
                            x.send(());
                        }

                        if dw
                            .transport_writer
                            .is_change_acknowledged(dw.last_change_sequence_number)
                        {
                            for n in dw.wait_for_acknowledgments_notification.drain(..) {
                                n.send(Ok(()));
                            }
                        }
                        dw.prune_obsolete_changes();
                    }
                }
                for dw in self
                    .domain_participant
                    .builtin_publisher
                    .stateful_data_writer_list_mut()
                {
                    let writer_eid = dw.transport_writer.guid().entity_id();
                    if !rtps_protection_ok(participant_config, writer_eid, was_rtps_protected) {
                        continue;
                    }
                    let requires_submsg = participant_config.is_some_and(|cfg| {
                        super::crypto_methods::is_builtin_submessage_protected(writer_eid, cfg)
                    });
                    if requires_submsg && !was_submessage_protected {
                        continue;
                    }
                    dw.transport_writer.on_acknack_submessage_received(
                        ack_nack_submessage,
                        message_receiver.source_guid_prefix(),
                    );
                }
            }
            RtpsSubmessageReadKind::NackFrag(nack_frag_submessage) => {
                let participant_config = self
                    .security_info
                    .as_ref()
                    .map(|s| &s.participant_security_config);
                for dw in self
                    .domain_participant
                    .user_defined_publisher_list
                    .iter_mut()
                    .flat_map(|p| p.data_writer_list.iter_mut())
                {
                    let writer_eid = dw.transport_writer.guid().entity_id();
                    if !rtps_protection_ok(participant_config, writer_eid, was_rtps_protected) {
                        continue;
                    }
                    let requires_submsg = dw
                        .security_config
                        .as_ref()
                        .is_some_and(|c| c.is_submessage_protected);
                    if requires_submsg && !was_submessage_protected {
                        continue;
                    }
                    dw.transport_writer.on_nack_frag_submessage_received(
                        nack_frag_submessage,
                        message_receiver.source_guid_prefix(),
                    );
                }
                for dw in self
                    .domain_participant
                    .builtin_publisher
                    .stateful_data_writer_list_mut()
                {
                    let writer_eid = dw.transport_writer.guid().entity_id();
                    if !rtps_protection_ok(participant_config, writer_eid, was_rtps_protected) {
                        continue;
                    }
                    let requires_submsg = participant_config.is_some_and(|cfg| {
                        super::crypto_methods::is_builtin_submessage_protected(writer_eid, cfg)
                    });
                    if requires_submsg && !was_submessage_protected {
                        continue;
                    }
                    dw.transport_writer.on_nack_frag_submessage_received(
                        nack_frag_submessage,
                        message_receiver.source_guid_prefix(),
                    );
                }
            }
            _ => (),
        }
    }

    fn handle_data_submessage_secure<Crypto: Cryptographic>(
        &mut self,
        message_receiver: &MessageReceiver<'_>,
        data_submessage: &DataSubmessage<'_>,
        was_rtps_protected: bool,
        was_submessage_protected: bool,
        mut crypto_plugin: Option<&mut Crypto>,
        crypto_handles: &super::crypto_methods::CryptoHandles<Crypto>,
    ) {
        let participant_config = self
            .security_info
            .as_ref()
            .map(|s| &s.participant_security_config);

        if (data_submessage.reader_id() == ENTITYID_SPDP_BUILTIN_PARTICIPANT_READER
            || (data_submessage.reader_id() == ENTITYID_UNKNOWN
                && data_submessage.writer_id() == ENTITYID_SPDP_BUILTIN_PARTICIPANT_WRITER))
            && was_rtps_protected
            || !participant_config.is_some_and(|cfg| cfg.is_rtps_psk_protected)
        {
            self.domain_participant
                .builtin_subscriber
                .dcps_participant_reader
                .on_data_submessage(
                    data_submessage,
                    message_receiver.source_guid_prefix(),
                    message_receiver.source_timestamp(),
                );
        }
        if let Some(stateless_reader) = &mut self
            .domain_participant
            .builtin_subscriber
            .participant_stateless_message_reader
        {
            if (data_submessage.reader_id() == ENTITYID_P2P_BUILTIN_PARTICIPANT_STATELESS_READER
                || (data_submessage.reader_id() == ENTITYID_UNKNOWN
                    && data_submessage.writer_id()
                        == ENTITYID_P2P_BUILTIN_PARTICIPANT_STATELESS_WRITER))
                && was_rtps_protected
                || !participant_config.is_some_and(|cfg| cfg.is_rtps_psk_protected)
            {
                stateless_reader.on_data_submessage(
                    data_submessage,
                    message_receiver.source_guid_prefix(),
                    message_receiver.source_timestamp(),
                );
            }
        }
        for dr in self
            .domain_participant
            .user_defined_subscriber_list
            .iter_mut()
            .flat_map(|s| s.data_reader_list.iter_mut())
        {
            let reader_guid = dr.transport_reader.guid();
            if !was_rtps_protected
                && participant_config
                    .is_some_and(|cfg| cfg.is_rtps_axk_protected || cfg.is_rtps_psk_protected)
            {
                continue;
            }
            let (requires_submsg, requires_payload) =
                dr.security_config.as_ref().map_or((false, false), |c| {
                    (c.is_submessage_protected, c.is_payload_protected)
                });
            if requires_submsg && !was_submessage_protected {
                continue;
            }
            if requires_payload && !data_submessage.serialized_payload().is_empty() {
                let remote_writer_guid = Guid::new(
                    message_receiver.source_guid_prefix(),
                    data_submessage.writer_id(),
                );
                let prev_len = dr.reader.changes.len();
                dr.reader.on_data_submessage(
                    data_submessage,
                    message_receiver.source_guid_prefix(),
                    message_receiver.source_timestamp(),
                );
                if dr.reader.changes.len() > prev_len {
                    let Some(crypto) = crypto_plugin.as_deref_mut() else {
                        dr.reader.changes.retain(|c| {
                            !(c.writer_guid == remote_writer_guid
                                && c.sequence_number == data_submessage.writer_sn())
                        });
                        continue;
                    };
                    match super::crypto_methods::decode_payload(
                        data_submessage.serialized_payload(),
                        data_submessage.inline_qos().data(),
                        reader_guid,
                        remote_writer_guid,
                        crypto,
                        crypto_handles,
                    ) {
                        Some(plain_payload) => {
                            if let Some(change) = dr.reader.changes.iter_mut().find(|c| {
                                c.writer_guid == remote_writer_guid
                                    && c.sequence_number == data_submessage.writer_sn()
                            }) {
                                change.data_value = plain_payload.into();
                            }
                        }
                        None => {
                            dr.reader.changes.retain(|c| {
                                !(c.writer_guid == remote_writer_guid
                                    && c.sequence_number == data_submessage.writer_sn())
                            });
                        }
                    }
                }
            } else {
                dr.reader.on_data_submessage(
                    data_submessage,
                    message_receiver.source_guid_prefix(),
                    message_receiver.source_timestamp(),
                );
            }
        }
        for dr in self
            .domain_participant
            .builtin_subscriber
            .stateful_data_reader_list_mut()
        {
            let reader_eid = dr.transport_reader.guid().entity_id();
            let rtps_ok = was_rtps_protected
                || !participant_config.is_some_and(|cfg| {
                    if super::crypto_methods::is_bootstrapping_entity(reader_eid) {
                        cfg.is_rtps_psk_protected
                    } else {
                        cfg.is_rtps_axk_protected || cfg.is_rtps_psk_protected
                    }
                });
            if !rtps_ok {
                continue;
            }
            let requires_submsg = participant_config.is_some_and(|cfg| {
                super::crypto_methods::is_builtin_submessage_protected(reader_eid, cfg)
            });
            if requires_submsg && !was_submessage_protected {
                continue;
            }
            dr.on_data_submessage(
                data_submessage,
                message_receiver.source_guid_prefix(),
                message_receiver.source_timestamp(),
            );
        }
    }

    #[inline]
    fn handle_gap_submessage_secure(
        &mut self,
        message_receiver: &MessageReceiver<'_>,
        gap_submessage: &GapSubmessage,
        was_rtps_protected: bool,
        was_submessage_protected: bool,
    ) {
        let participant_config = self
            .security_info
            .as_ref()
            .map(|s| &s.participant_security_config);
        for dr in self
            .domain_participant
            .user_defined_subscriber_list
            .iter_mut()
            .flat_map(|s| s.data_reader_list.iter_mut())
        {
            let reader_eid = dr.transport_reader.guid().entity_id();
            if !was_rtps_protected
                && participant_config
                    .is_some_and(|cfg| cfg.is_rtps_axk_protected || cfg.is_rtps_psk_protected)
            {
                continue;
            }
            let requires_submsg = dr
                .security_config
                .as_ref()
                .is_some_and(|c| c.is_submessage_protected);
            if requires_submsg && !was_submessage_protected {
                continue;
            }
            let writer_guid = Guid::new(
                message_receiver.source_guid_prefix(),
                gap_submessage.writer_id(),
            );
            if let Some(writer_proxy) = dr.transport_reader.matched_writer_lookup(writer_guid) {
                let _ = reader_eid;
                for seq_num in gap_submessage.gap_start()..gap_submessage.gap_list().base() {
                    writer_proxy.irrelevant_change_set(seq_num)
                }

                for seq_num in gap_submessage.gap_list().set() {
                    writer_proxy.irrelevant_change_set(seq_num)
                }
            }
        }
        for dr in self
            .domain_participant
            .builtin_subscriber
            .stateful_data_reader_list_mut()
        {
            let reader_eid = dr.transport_reader.guid().entity_id();
            let rtps_ok = was_rtps_protected
                || !participant_config.is_some_and(|cfg| {
                    if super::crypto_methods::is_bootstrapping_entity(reader_eid) {
                        cfg.is_rtps_psk_protected
                    } else {
                        cfg.is_rtps_axk_protected || cfg.is_rtps_psk_protected
                    }
                });
            if !rtps_ok {
                continue;
            }
            let requires_submsg = participant_config.is_some_and(|cfg| {
                super::crypto_methods::is_builtin_submessage_protected(reader_eid, cfg)
            });
            if requires_submsg && !was_submessage_protected {
                continue;
            }
            let writer_guid = Guid::new(
                message_receiver.source_guid_prefix(),
                gap_submessage.writer_id(),
            );
            if let Some(writer_proxy) = dr.transport_reader.matched_writer_lookup(writer_guid) {
                for seq_num in gap_submessage.gap_start()..gap_submessage.gap_list().base() {
                    writer_proxy.irrelevant_change_set(seq_num)
                }

                for seq_num in gap_submessage.gap_list().set() {
                    writer_proxy.irrelevant_change_set(seq_num)
                }
            }
        }
    }

    fn handle_heartbeat_submessage_secure(
        &mut self,
        message_receiver: &MessageReceiver<'_>,
        heartbeat_submessage: &HeartbeatSubmessage,
        was_rtps_protected: bool,
        was_submessage_protected: bool,
    ) {
        let participant_config = self
            .security_info
            .as_ref()
            .map(|s| &s.participant_security_config);
        for s in self
            .domain_participant
            .user_defined_subscriber_list
            .iter_mut()
        {
            for dr in s.data_reader_list.iter_mut() {
                if !was_rtps_protected
                    && participant_config
                        .is_some_and(|cfg| cfg.is_rtps_axk_protected || cfg.is_rtps_psk_protected)
                {
                    continue;
                }
                let requires_submsg = dr
                    .security_config
                    .as_ref()
                    .is_some_and(|c| c.is_submessage_protected);
                if requires_submsg && !was_submessage_protected {
                    continue;
                }
                let writer_guid = Guid::new(
                    message_receiver.source_guid_prefix(),
                    heartbeat_submessage.writer_id(),
                );
                if let Some(writer_proxy) = dr.transport_reader.matched_writer_lookup(writer_guid) {
                    if writer_proxy.last_received_heartbeat_count() < heartbeat_submessage.count() {
                        writer_proxy
                            .set_last_received_heartbeat_count(heartbeat_submessage.count());
                        writer_proxy.missing_changes_update(heartbeat_submessage.last_sn());
                        writer_proxy.lost_changes_update(heartbeat_submessage.first_sn());

                        let must_send_acknacks = !heartbeat_submessage.final_flag()
                            || (!heartbeat_submessage.liveliness_flag()
                                && writer_proxy.missing_changes().count() > 0);
                        writer_proxy.set_must_send_acknacks(must_send_acknacks);
                    }
                }

                if dr.transport_reader.is_historical_data_received() {
                    for n in dr.wait_for_historical_data_notification.drain(..) {
                        n.send(Ok(()));
                    }
                }
            }
        }
        for dr in self
            .domain_participant
            .builtin_subscriber
            .stateful_data_reader_list_mut()
        {
            let reader_eid = dr.transport_reader.guid().entity_id();
            let rtps_ok = was_rtps_protected
                || !participant_config.is_some_and(|cfg| {
                    if super::crypto_methods::is_bootstrapping_entity(reader_eid) {
                        cfg.is_rtps_psk_protected
                    } else {
                        cfg.is_rtps_axk_protected || cfg.is_rtps_psk_protected
                    }
                });
            if !rtps_ok {
                continue;
            }
            let requires_submsg = participant_config.is_some_and(|cfg| {
                super::crypto_methods::is_builtin_submessage_protected(reader_eid, cfg)
            });
            if requires_submsg && !was_submessage_protected {
                continue;
            }
            let writer_guid = Guid::new(
                message_receiver.source_guid_prefix(),
                heartbeat_submessage.writer_id(),
            );
            if let Some(writer_proxy) = dr.transport_reader.matched_writer_lookup(writer_guid) {
                if writer_proxy.last_received_heartbeat_count() < heartbeat_submessage.count() {
                    writer_proxy.set_last_received_heartbeat_count(heartbeat_submessage.count());
                    writer_proxy.missing_changes_update(heartbeat_submessage.last_sn());
                    writer_proxy.lost_changes_update(heartbeat_submessage.first_sn());

                    let must_send_acknacks = !heartbeat_submessage.final_flag()
                        || (!heartbeat_submessage.liveliness_flag()
                            && writer_proxy.missing_changes().count() > 0);
                    writer_proxy.set_must_send_acknacks(must_send_acknacks);
                }
            }
        }
    }

    fn handle_data_frag_submessage_secure<Crypto: Cryptographic>(
        &mut self,
        message_receiver: &MessageReceiver<'_>,
        data_frag_submessage: &DataFragSubmessage,
        was_rtps_protected: bool,
        was_submessage_protected: bool,
        mut crypto_plugin: Option<&mut Crypto>,
        crypto_handles: &super::crypto_methods::CryptoHandles<Crypto>,
    ) {
        let participant_config = self
            .security_info
            .as_ref()
            .map(|s| &s.participant_security_config);
        for dr in self
            .domain_participant
            .user_defined_subscriber_list
            .iter_mut()
            .flat_map(|s| s.data_reader_list.iter_mut())
        {
            let reader_guid = dr.transport_reader.guid();
            if !was_rtps_protected
                && participant_config
                    .is_some_and(|cfg| cfg.is_rtps_axk_protected || cfg.is_rtps_psk_protected)
            {
                continue;
            }
            let (requires_submsg, requires_payload) =
                dr.security_config.as_ref().map_or((false, false), |c| {
                    (c.is_submessage_protected, c.is_payload_protected)
                });
            if requires_submsg && !was_submessage_protected {
                continue;
            }
            if requires_payload {
                let remote_writer_guid = Guid::new(
                    message_receiver.source_guid_prefix(),
                    data_frag_submessage.writer_id(),
                );
                let seq_num = data_frag_submessage.writer_sn();
                let first_frag_inline_qos = if data_frag_submessage.fragment_starting_num() == 1 {
                    Some(data_frag_submessage.inline_qos().data().to_vec())
                } else {
                    dr.transport_reader
                        .matched_writer(remote_writer_guid)
                        .and_then(|wp| {
                            wp.frag_buffer()
                                .iter()
                                .find(|f| {
                                    f.writer_sn() == seq_num && f.fragment_starting_num() == 1
                                })
                                .map(|f| f.inline_qos().data().to_vec())
                        })
                };
                let prev_len = dr.reader.changes.len();
                dr.reader.on_data_frag_submessage(
                    data_frag_submessage,
                    message_receiver.source_guid_prefix(),
                    message_receiver.source_timestamp(),
                );
                if dr.reader.changes.len() > prev_len {
                    let Some(change_pos) = dr.reader.changes.iter().position(|c| {
                        c.writer_guid == remote_writer_guid && c.sequence_number == seq_num
                    }) else {
                        continue;
                    };
                    if dr.reader.changes[change_pos].data_value.is_empty() {
                        continue;
                    }
                    let Some(crypto) = crypto_plugin.as_deref_mut() else {
                        dr.reader.changes.remove(change_pos);
                        continue;
                    };
                    let qos_slice = first_frag_inline_qos.as_deref().unwrap_or(&[]);
                    match super::crypto_methods::decode_payload(
                        dr.reader.changes[change_pos].data_value.as_ref(),
                        qos_slice,
                        reader_guid,
                        remote_writer_guid,
                        crypto,
                        crypto_handles,
                    ) {
                        Some(plain_payload) => {
                            dr.reader.changes[change_pos].data_value = plain_payload.into();
                        }
                        None => {
                            dr.reader.changes.remove(change_pos);
                        }
                    }
                }
            } else {
                dr.reader.on_data_frag_submessage(
                    data_frag_submessage,
                    message_receiver.source_guid_prefix(),
                    message_receiver.source_timestamp(),
                );
            }
        }
        for dr in self
            .domain_participant
            .builtin_subscriber
            .stateful_data_reader_list_mut()
        {
            let reader_eid = dr.transport_reader.guid().entity_id();
            let rtps_ok = was_rtps_protected
                || !participant_config.is_some_and(|cfg| {
                    if super::crypto_methods::is_bootstrapping_entity(reader_eid) {
                        cfg.is_rtps_psk_protected
                    } else {
                        cfg.is_rtps_axk_protected || cfg.is_rtps_psk_protected
                    }
                });
            if !rtps_ok {
                continue;
            }
            let requires_submsg = participant_config.is_some_and(|cfg| {
                super::crypto_methods::is_builtin_submessage_protected(reader_eid, cfg)
            });
            if requires_submsg && !was_submessage_protected {
                continue;
            }
            dr.on_data_frag_submessage(
                data_frag_submessage,
                message_receiver.source_guid_prefix(),
                message_receiver.source_timestamp(),
            );
        }
    }

    pub fn write_messages_secure<Crypto: Cryptographic>(
        &mut self,
        now: Time,
        transport_participant: &mut impl crate::transport::interface::RtpsParticipant,
        mut crypto_plugin: Option<&mut Crypto>,
        crypto_handles: &super::crypto_methods::CryptoHandles<Crypto>,
    ) {
        let participant_config = self
            .security_info
            .as_ref()
            .map(|s| &s.participant_security_config);

        write_stateless_writer_messages_secure(
            &mut self
                .domain_participant
                .builtin_publisher
                .dcps_participant_writer,
            transport_participant,
            crypto_plugin.as_deref_mut(),
            crypto_handles,
            participant_config,
        );
        if let Some(stateless_writer) = &mut self
            .domain_participant
            .builtin_publisher
            .participant_stateless_message_writer
        {
            write_stateless_writer_messages_secure(
                stateless_writer,
                transport_participant,
                crypto_plugin.as_deref_mut(),
                crypto_handles,
                participant_config,
            );
        }
        for dr in self
            .domain_participant
            .user_defined_subscriber_list
            .iter_mut()
            .flat_map(|s| s.data_reader_list.iter_mut())
        {
            let is_submessage_protected = dr
                .security_config
                .as_ref()
                .is_some_and(|c| c.is_submessage_protected);
            write_stateful_reader_messages_secure(
                &mut dr.reader,
                is_submessage_protected,
                transport_participant,
                crypto_plugin.as_deref_mut(),
                crypto_handles,
                participant_config,
            );
        }
        for dr in self
            .domain_participant
            .builtin_subscriber
            .stateful_data_reader_list_mut()
        {
            let is_submessage_protected = participant_config.is_some_and(|cfg| {
                super::crypto_methods::is_builtin_submessage_protected(
                    dr.transport_reader.guid().entity_id(),
                    cfg,
                )
            });
            write_stateful_reader_messages_secure(
                dr,
                is_submessage_protected,
                transport_participant,
                crypto_plugin.as_deref_mut(),
                crypto_handles,
                participant_config,
            );
        }
        for dw in self
            .domain_participant
            .builtin_publisher
            .stateful_data_writer_list_mut()
        {
            let is_submessage_protected = participant_config.is_some_and(|cfg| {
                super::crypto_methods::is_builtin_submessage_protected(
                    dw.transport_writer.guid().entity_id(),
                    cfg,
                )
            });
            write_stateful_writer_messages_secure(
                dw,
                false,
                is_submessage_protected,
                now,
                transport_participant,
                crypto_plugin.as_deref_mut(),
                crypto_handles,
                participant_config,
            );
        }
        for dw in self
            .domain_participant
            .user_defined_publisher_list
            .iter_mut()
            .flat_map(|p| p.data_writer_list.iter_mut())
        {
            let (is_payload_protected, is_submessage_protected) =
                dw.security_config.as_ref().map_or((false, false), |c| {
                    (c.is_payload_protected, c.is_submessage_protected)
                });
            write_stateful_writer_messages_secure(
                &mut dw.writer,
                is_payload_protected,
                is_submessage_protected,
                now,
                transport_participant,
                crypto_plugin.as_deref_mut(),
                crypto_handles,
                participant_config,
            );
        }
        self.process_pending_write_samples(
            now,
            transport_participant,
            crypto_plugin,
            crypto_handles,
        );
    }
}

/// Sends an RTPS message from already-serialized submessage byte slices, applying
/// `CryptoTransform::encode_rtps_message` when required by `participant_security_config`.
#[expect(clippy::too_many_arguments)]
fn send_raw_rtps_message_secure<Crypto: Cryptographic>(
    guid_prefix: crate::transport::types::GuidPrefix,
    locators: &[crate::transport::types::Locator],
    destination_prefix: Option<crate::transport::types::GuidPrefix>,
    is_bootstrapping: bool,
    raw_submessages: &[&[u8]],
    transport_participant: &mut impl crate::transport::interface::RtpsParticipant,
    crypto_plugin: Option<&mut Crypto>,
    crypto_handles: &super::crypto_methods::CryptoHandles<Crypto>,
    participant_security_config: Option<&ParticipantSecurityConfig>,
) {
    use crate::transport::interface::Write as _;

    if let (Some(crypto), Some(config)) = (crypto_plugin, participant_security_config) {
        let needs_rtps_check = if is_bootstrapping {
            config.is_rtps_psk_protected
        } else {
            config.is_rtps_axk_protected || config.is_rtps_psk_protected
        };
        if needs_rtps_check {
            let header = RtpsMessageHeader::new(PROTOCOLVERSION, VENDOR_ID_S2E, guid_prefix);
            let mut plain_msg = Vec::new();
            write_raw_rtps_message(&header, raw_submessages, &mut plain_msg);
            match super::crypto_methods::encode_rtps_message_if_needed(
                &plain_msg,
                destination_prefix,
                is_bootstrapping,
                crypto,
                crypto_handles,
                config,
            ) {
                Ok(Some(encoded)) => {
                    let mut writer = transport_participant.writer(locators);
                    writer.write(&encoded);
                    writer.flush();
                }
                Ok(None) => {
                    let mut writer = transport_participant.writer(locators);
                    writer.write(&plain_msg);
                    writer.flush();
                }
                Err(()) => {
                    // SecurityException or missing handle: drop message.
                }
            }
            return;
        }
    }

    let mut writer = transport_participant.writer(locators);
    write_raw_submessages_into_transport(raw_submessages, guid_prefix, &mut writer);
    writer.flush();
}

/// Encodes non-interpreter writer submessages when `is_submessage_protected` is `true`,
/// then sends the resulting RTPS message through `send_raw_rtps_message_secure`.
#[expect(clippy::too_many_arguments)]
fn send_writer_submessages_secure<Crypto: Cryptographic>(
    local_writer_guid: Guid,
    remote_reader_guid: Guid,
    locators: &[crate::transport::types::Locator],
    interpreter_submessages: &[&(dyn Submessage + Send)],
    protected_submessages: &[&(dyn Submessage + Send)],
    is_submessage_protected: bool,
    transport_participant: &mut impl crate::transport::interface::RtpsParticipant,
    mut crypto_plugin: Option<&mut Crypto>,
    crypto_handles: &super::crypto_methods::CryptoHandles<Crypto>,
    participant_security_config: Option<&ParticipantSecurityConfig>,
) {
    use crate::transport::interface::Write as _;

    let guid_prefix = local_writer_guid.prefix();
    let is_bootstrapping =
        super::crypto_methods::is_bootstrapping_entity(local_writer_guid.entity_id());
    let needs_rtps_encoding = participant_security_config.is_some_and(|cfg| {
        if is_bootstrapping {
            cfg.is_rtps_psk_protected
        } else {
            cfg.is_rtps_axk_protected || cfg.is_rtps_psk_protected
        }
    });

    if !(is_submessage_protected || needs_rtps_encoding && crypto_plugin.is_some()) {
        let mut all: Vec<&(dyn Submessage + Send)> =
            Vec::with_capacity(interpreter_submessages.len() + protected_submessages.len());
        all.extend_from_slice(interpreter_submessages);
        all.extend_from_slice(protected_submessages);
        let mut writer = transport_participant.writer(locators);
        write_submessages_into_transport(&all, guid_prefix, &mut writer);
        writer.flush();
        return;
    }

    let mut owned_submessages: Vec<Vec<u8>> =
        Vec::with_capacity(interpreter_submessages.len() + protected_submessages.len());
    for s in interpreter_submessages {
        owned_submessages.push(write_submessage_into_bytes_vec(*s));
    }
    for s in protected_submessages {
        let plain = write_submessage_into_bytes_vec(*s);
        if is_submessage_protected {
            let Some(crypto) = crypto_plugin.as_deref_mut() else {
                // Protected writer cannot send unencoded submessages without a crypto plugin.
                return;
            };
            let Some(encoded) = super::crypto_methods::encode_writer_submessage(
                &plain,
                local_writer_guid,
                remote_reader_guid,
                crypto,
                crypto_handles,
            ) else {
                return;
            };
            owned_submessages.push(encoded);
        } else {
            owned_submessages.push(plain);
        }
    }

    let raw_refs: Vec<&[u8]> = owned_submessages.iter().map(Vec::as_slice).collect();
    send_raw_rtps_message_secure(
        guid_prefix,
        locators,
        Some(remote_reader_guid.prefix()),
        is_bootstrapping,
        &raw_refs,
        transport_participant,
        crypto_plugin,
        crypto_handles,
        participant_security_config,
    );
}

/// Encodes non-interpreter reader submessages when `is_submessage_protected` is `true`,
/// then sends the resulting RTPS message through `send_raw_rtps_message_secure`.
#[expect(clippy::too_many_arguments)]
fn send_reader_submessages_secure<Crypto: Cryptographic>(
    local_reader_guid: Guid,
    remote_writer_guid: Guid,
    locators: &[crate::transport::types::Locator],
    interpreter_submessages: &[&(dyn Submessage + Send)],
    protected_submessages: &[&(dyn Submessage + Send)],
    is_submessage_protected: bool,
    transport_participant: &mut impl crate::transport::interface::RtpsParticipant,
    mut crypto_plugin: Option<&mut Crypto>,
    crypto_handles: &super::crypto_methods::CryptoHandles<Crypto>,
    participant_security_config: Option<&ParticipantSecurityConfig>,
) {
    use crate::transport::interface::Write as _;

    let guid_prefix = local_reader_guid.prefix();
    let is_bootstrapping =
        super::crypto_methods::is_bootstrapping_entity(local_reader_guid.entity_id());
    let needs_rtps_encoding = participant_security_config.is_some_and(|cfg| {
        if is_bootstrapping {
            cfg.is_rtps_psk_protected
        } else {
            cfg.is_rtps_axk_protected || cfg.is_rtps_psk_protected
        }
    });

    if !(is_submessage_protected || needs_rtps_encoding && crypto_plugin.is_some()) {
        let mut all: Vec<&(dyn Submessage + Send)> =
            Vec::with_capacity(interpreter_submessages.len() + protected_submessages.len());
        all.extend_from_slice(interpreter_submessages);
        all.extend_from_slice(protected_submessages);
        let mut writer = transport_participant.writer(locators);
        write_submessages_into_transport(&all, guid_prefix, &mut writer);
        writer.flush();
        return;
    }

    let mut owned_submessages: Vec<Vec<u8>> =
        Vec::with_capacity(interpreter_submessages.len() + protected_submessages.len());
    for s in interpreter_submessages {
        owned_submessages.push(write_submessage_into_bytes_vec(*s));
    }
    for s in protected_submessages {
        let plain = write_submessage_into_bytes_vec(*s);
        if is_submessage_protected {
            let Some(crypto) = crypto_plugin.as_deref_mut() else {
                return;
            };
            let Some(encoded) = super::crypto_methods::encode_reader_submessage(
                &plain,
                local_reader_guid,
                remote_writer_guid,
                crypto,
                crypto_handles,
            ) else {
                return;
            };
            owned_submessages.push(encoded);
        } else {
            owned_submessages.push(plain);
        }
    }

    let raw_refs: Vec<&[u8]> = owned_submessages.iter().map(Vec::as_slice).collect();
    send_raw_rtps_message_secure(
        guid_prefix,
        locators,
        Some(remote_writer_guid.prefix()),
        is_bootstrapping,
        &raw_refs,
        transport_participant,
        crypto_plugin,
        crypto_handles,
        participant_security_config,
    );
}

/// Sends a writer `CacheChangeWrite` as `DATA` or fragmented `DATA_FRAG` submessages,
/// encoding the payload transiently at send time when `is_payload_protected` is `true`
/// and discarding `extra_inline_qos` immediately afterwards.
#[expect(clippy::too_many_arguments)]
fn send_writer_cache_change_secure<Crypto: Cryptographic>(
    local_writer_guid: Guid,
    reader_proxy: &mut RtpsReaderProxy,
    cache_change: &CacheChangeWrite,
    data_max_size_serialized: usize,
    seq_num_min: Option<i64>,
    seq_num_max: Option<i64>,
    now: Time,
    reliable: bool,
    with_heartbeat: bool,
    is_payload_protected: bool,
    is_submessage_protected: bool,
    transport_participant: &mut impl crate::transport::interface::RtpsParticipant,
    mut crypto_plugin: Option<&mut Crypto>,
    crypto_handles: &super::crypto_methods::CryptoHandles<Crypto>,
    participant_security_config: Option<&ParticipantSecurityConfig>,
) {
    let remote_reader_guid = reader_proxy.remote_reader_guid();
    let writer_id = local_writer_guid.entity_id();
    let reader_id = remote_reader_guid.entity_id();

    let encoded_payload_pair = if is_payload_protected && !cache_change.data_value.is_empty() {
        let Some(crypto) = crypto_plugin.as_deref_mut() else {
            return;
        };
        match super::crypto_methods::encode_payload(
            cache_change.data_value.as_ref(),
            local_writer_guid,
            crypto,
            crypto_handles,
        ) {
            Some(pair) => Some(pair),
            None => return,
        }
    } else {
        None
    };

    let (payload, extra_inline_qos): (&[u8], &[u8]) = match &encoded_payload_pair {
        Some((enc, qos)) => (enc.as_slice(), qos.as_slice()),
        None => (cache_change.data_value.as_ref(), &[]),
    };

    let number_of_fragments = payload.len().div_ceil(data_max_size_serialized);
    let info_dst = InfoDestinationSubmessage::new(remote_reader_guid.prefix());
    let info_timestamp = InfoTimestampSubmessage::new(false, cache_change.source_timestamp.into());

    if number_of_fragments > 1 && (!reliable || cache_change.inline_qos.kind == ChangeKind::Alive) {
        for fragment_number in 0..number_of_fragments {
            let inline_qos_flag = fragment_number == 0;
            let start = fragment_number * data_max_size_serialized;
            let end = core::cmp::min(
                (fragment_number + 1) * data_max_size_serialized,
                payload.len(),
            );
            let mut data_frag = DataFragSubmessageWrite::new(
                inline_qos_flag,
                false,
                false,
                reader_id,
                writer_id,
                cache_change.sequence_number,
                (fragment_number + 1) as u32,
                1,
                data_max_size_serialized as u16,
                payload.len() as u32,
                cache_change.inline_qos,
                &payload[start..end],
            );
            if inline_qos_flag && !extra_inline_qos.is_empty() {
                data_frag = data_frag.with_extra_inline_qos(extra_inline_qos);
            }

            let heartbeat = if with_heartbeat && fragment_number == number_of_fragments - 1 {
                let first_sn = seq_num_min
                    .unwrap_or(1)
                    .max(reader_proxy.first_relevant_sample_seq_num());
                let last_sn = seq_num_max.unwrap_or(0).max(first_sn - 1);
                Some(
                    reader_proxy
                        .heartbeat_machine()
                        .generate_new_heartbeat(writer_id, first_sn, last_sn, now, false),
                )
            } else {
                None
            };

            if let Some(heartbeat) = &heartbeat {
                send_writer_submessages_secure(
                    local_writer_guid,
                    remote_reader_guid,
                    reader_proxy.unicast_locator_list(),
                    &[&info_dst, &info_timestamp],
                    &[&data_frag, heartbeat],
                    is_submessage_protected,
                    transport_participant,
                    crypto_plugin.as_deref_mut(),
                    crypto_handles,
                    participant_security_config,
                );
            } else {
                send_writer_submessages_secure(
                    local_writer_guid,
                    remote_reader_guid,
                    reader_proxy.unicast_locator_list(),
                    &[&info_dst, &info_timestamp],
                    &[&data_frag],
                    is_submessage_protected,
                    transport_participant,
                    crypto_plugin.as_deref_mut(),
                    crypto_handles,
                    participant_security_config,
                );
            }
        }
    } else {
        let (data_flag, key_flag) = if payload.is_empty() {
            (false, false)
        } else {
            match cache_change.inline_qos.kind {
                ChangeKind::Alive | ChangeKind::AliveFiltered => (true, false),
                ChangeKind::NotAliveDisposed
                | ChangeKind::NotAliveUnregistered
                | ChangeKind::NotAliveDisposedUnregistered => (false, true),
            }
        };
        let mut data_submessage = DataSubmessageWrite::new(
            true,
            data_flag,
            key_flag,
            false,
            reader_id,
            writer_id,
            cache_change.sequence_number,
            cache_change.inline_qos,
            payload,
        );
        if !extra_inline_qos.is_empty() {
            data_submessage = data_submessage.with_extra_inline_qos(extra_inline_qos);
        }

        if with_heartbeat {
            let first_sn = seq_num_min
                .unwrap_or(1)
                .max(reader_proxy.first_relevant_sample_seq_num());
            let last_sn = seq_num_max.unwrap_or(0).max(first_sn - 1);
            let heartbeat = reader_proxy
                .heartbeat_machine()
                .generate_new_heartbeat(writer_id, first_sn, last_sn, now, false);
            send_writer_submessages_secure(
                local_writer_guid,
                remote_reader_guid,
                reader_proxy.unicast_locator_list(),
                &[&info_dst, &info_timestamp],
                &[&data_submessage, &heartbeat],
                is_submessage_protected,
                transport_participant,
                crypto_plugin,
                crypto_handles,
                participant_security_config,
            );
        } else {
            send_writer_submessages_secure(
                local_writer_guid,
                remote_reader_guid,
                reader_proxy.unicast_locator_list(),
                &[&info_dst, &info_timestamp],
                &[&data_submessage],
                is_submessage_protected,
                transport_participant,
                crypto_plugin,
                crypto_handles,
                participant_security_config,
            );
        }
    }
}

pub(crate) fn write_stateless_writer_messages(
    writer: &mut DataWriterEntity<RtpsStatelessWriter>,
    transport_participant: &mut impl crate::transport::interface::RtpsParticipant,
) {
    let empty_handles = super::crypto_methods::CryptoHandles::<()>::default();
    write_stateless_writer_messages_secure(
        writer,
        transport_participant,
        None,
        &empty_handles,
        None,
    );
}

pub(crate) fn write_stateless_writer_messages_secure<Crypto: Cryptographic>(
    writer: &mut DataWriterEntity<RtpsStatelessWriter>,
    transport_participant: &mut impl crate::transport::interface::RtpsParticipant,
    mut crypto_plugin: Option<&mut Crypto>,
    crypto_handles: &super::crypto_methods::CryptoHandles<Crypto>,
    participant_security_config: Option<&ParticipantSecurityConfig>,
) {
    use crate::transport::interface::Write as _;

    if writer.changes.is_empty() {
        return;
    }

    let writer_guid = writer.transport_writer.guid();
    let guid_prefix = writer_guid.prefix();
    let writer_id = writer_guid.entity_id();
    let is_bootstrapping = super::crypto_methods::is_bootstrapping_entity(writer_id);
    let needs_rtps_encoding = participant_security_config.is_some_and(|cfg| {
        if is_bootstrapping {
            cfg.is_rtps_psk_protected
        } else {
            cfg.is_rtps_axk_protected || cfg.is_rtps_psk_protected
        }
    });
    let changes = &writer.changes;

    for reader_locator in writer.transport_writer.reader_locator_list() {
        while let Some(unsent_change_seq_num) = reader_locator.next_unsent_change(changes.iter()) {
            let locators = [reader_locator.locator()];

            if let Some(cache_change) = changes
                .iter()
                .find(|cc| cc.sequence_number == unsent_change_seq_num)
            {
                let info_ts_submessage =
                    InfoTimestampSubmessage::new(false, cache_change.source_timestamp.into());
                let data_submessage = cache_change.as_data_submessage(ENTITYID_UNKNOWN, writer_id);

                if needs_rtps_encoding && crypto_plugin.is_some() {
                    let raw_ts = write_submessage_into_bytes_vec(&info_ts_submessage);
                    let raw_data = write_submessage_into_bytes_vec(&data_submessage);
                    send_raw_rtps_message_secure(
                        guid_prefix,
                        &locators,
                        None,
                        is_bootstrapping,
                        &[&raw_ts, &raw_data],
                        transport_participant,
                        crypto_plugin.as_deref_mut(),
                        crypto_handles,
                        participant_security_config,
                    );
                } else {
                    let mut transport_writer = transport_participant.writer(&locators);
                    write_submessages_into_transport(
                        &[&info_ts_submessage, &data_submessage],
                        guid_prefix,
                        &mut transport_writer,
                    );
                    transport_writer.flush();
                }
            } else {
                let gap_submessage = GapSubmessage::new(
                    ENTITYID_UNKNOWN,
                    writer_id,
                    unsent_change_seq_num,
                    SequenceNumberSet::new(unsent_change_seq_num + 1, []),
                );
                if needs_rtps_encoding && crypto_plugin.is_some() {
                    let raw_gap = write_submessage_into_bytes_vec(&gap_submessage);
                    send_raw_rtps_message_secure(
                        guid_prefix,
                        &locators,
                        None,
                        is_bootstrapping,
                        &[&raw_gap],
                        transport_participant,
                        crypto_plugin.as_deref_mut(),
                        crypto_handles,
                        participant_security_config,
                    );
                } else {
                    let mut transport_writer = transport_participant.writer(&locators);
                    write_submessages_into_transport(
                        &[&gap_submessage],
                        guid_prefix,
                        &mut transport_writer,
                    );
                    transport_writer.flush();
                }
            }
            reader_locator.set_highest_sent_change_sn(unsent_change_seq_num);
        }
    }
}

pub(crate) fn write_stateful_writer_messages(
    writer: &mut DataWriterEntity<RtpsStatefulWriter>,
    now: Time,
    transport_participant: &mut impl crate::transport::interface::RtpsParticipant,
) {
    let empty_handles = super::crypto_methods::CryptoHandles::<()>::default();
    write_stateful_writer_messages_secure(
        writer,
        false,
        false,
        now,
        transport_participant,
        None,
        &empty_handles,
        None,
    );
}

#[expect(clippy::too_many_arguments)]
pub(crate) fn write_stateful_writer_messages_secure<Crypto: Cryptographic>(
    writer: &mut DataWriterEntity<RtpsStatefulWriter>,
    is_payload_protected: bool,
    is_submessage_protected: bool,
    now: Time,
    transport_participant: &mut impl crate::transport::interface::RtpsParticipant,
    mut crypto_plugin: Option<&mut Crypto>,
    crypto_handles: &super::crypto_methods::CryptoHandles<Crypto>,
    participant_security_config: Option<&ParticipantSecurityConfig>,
) {
    if writer.changes.is_empty() {
        return;
    }

    let writer_guid = writer.transport_writer.guid();
    let data_max_size_serialized = writer.transport_writer.data_max_size_serialized();
    let heartbeat_period = writer.transport_writer.heartbeat_period();
    let changes = &writer.changes;

    for reader_proxy in writer.transport_writer.matched_readers_mut() {
        match reader_proxy.reliability() {
            ReliabilityKind::BestEffort => write_reader_proxy_best_effort(
                reader_proxy,
                writer_guid,
                changes,
                data_max_size_serialized,
                is_payload_protected,
                is_submessage_protected,
                transport_participant,
                now,
                crypto_plugin.as_deref_mut(),
                crypto_handles,
                participant_security_config,
            ),
            ReliabilityKind::Reliable => write_reader_proxy_reliable(
                reader_proxy,
                writer_guid,
                changes,
                data_max_size_serialized,
                heartbeat_period,
                is_payload_protected,
                is_submessage_protected,
                transport_participant,
                now,
                crypto_plugin.as_deref_mut(),
                crypto_handles,
                participant_security_config,
            ),
        }
    }
}

#[expect(clippy::too_many_arguments)]
fn write_reader_proxy_best_effort<Crypto: Cryptographic>(
    reader_proxy: &mut RtpsReaderProxy,
    local_writer_guid: Guid,
    changes: &[CacheChangeWrite],
    data_max_size_serialized: usize,
    is_payload_protected: bool,
    is_submessage_protected: bool,
    transport_participant: &mut impl crate::transport::interface::RtpsParticipant,
    now: Time,
    mut crypto_plugin: Option<&mut Crypto>,
    crypto_handles: &super::crypto_methods::CryptoHandles<Crypto>,
    participant_security_config: Option<&ParticipantSecurityConfig>,
) {
    while let Some(next_unsent_change_seq_num) = reader_proxy.next_unsent_change(changes) {
        if let Some(cache_change) = changes.iter().find(|cc| {
            cc.sequence_number == next_unsent_change_seq_num
                && next_unsent_change_seq_num >= reader_proxy.first_relevant_sample_seq_num()
        }) {
            send_writer_cache_change_secure(
                local_writer_guid,
                reader_proxy,
                cache_change,
                data_max_size_serialized,
                None,
                None,
                now,
                false,
                false,
                is_payload_protected,
                is_submessage_protected,
                transport_participant,
                crypto_plugin.as_deref_mut(),
                crypto_handles,
                participant_security_config,
            );
        }

        reader_proxy.set_highest_sent_seq_num(next_unsent_change_seq_num);
    }
}

#[expect(clippy::too_many_arguments)]
fn write_reader_proxy_reliable<Crypto: Cryptographic>(
    reader_proxy: &mut RtpsReaderProxy,
    local_writer_guid: Guid,
    changes: &[CacheChangeWrite],
    data_max_size_serialized: usize,
    heartbeat_period: RtpsDuration,
    is_payload_protected: bool,
    is_submessage_protected: bool,
    transport_participant: &mut impl crate::transport::interface::RtpsParticipant,
    now: Time,
    mut crypto_plugin: Option<&mut Crypto>,
    crypto_handles: &super::crypto_methods::CryptoHandles<Crypto>,
    participant_security_config: Option<&ParticipantSecurityConfig>,
) {
    let writer_id = local_writer_guid.entity_id();
    let remote_reader_guid = reader_proxy.remote_reader_guid();
    let seq_num_min = changes.first().map(|cc| cc.sequence_number);
    let seq_num_max = changes.last().map(|cc| cc.sequence_number);

    // Top part of the state machine - Figure 8.19 RTPS standard
    if reader_proxy.unsent_changes(changes) {
        while let Some(next_unsent_change_seq_num) = reader_proxy.next_unsent_change(changes) {
            if next_unsent_change_seq_num > reader_proxy.highest_sent_seq_num() + 1 {
                let gap_start_sequence_number = reader_proxy.highest_sent_seq_num() + 1;
                let gap_end_sequence_number = next_unsent_change_seq_num - 1;
                let gap_submessage = GapSubmessage::new(
                    remote_reader_guid.entity_id(),
                    writer_id,
                    gap_start_sequence_number,
                    SequenceNumberSet::new(gap_end_sequence_number + 1, []),
                );
                let info_dst = InfoDestinationSubmessage::new(remote_reader_guid.prefix());
                send_writer_submessages_secure(
                    local_writer_guid,
                    remote_reader_guid,
                    reader_proxy.unicast_locator_list(),
                    &[&info_dst],
                    &[&gap_submessage],
                    is_submessage_protected,
                    transport_participant,
                    crypto_plugin.as_deref_mut(),
                    crypto_handles,
                    participant_security_config,
                );
                reader_proxy.set_highest_sent_seq_num(gap_end_sequence_number);
            }

            if let Some(cache_change) = changes.iter().find(|cc| {
                cc.sequence_number == next_unsent_change_seq_num
                    && next_unsent_change_seq_num >= reader_proxy.first_relevant_sample_seq_num()
            }) {
                send_writer_cache_change_secure(
                    local_writer_guid,
                    reader_proxy,
                    cache_change,
                    data_max_size_serialized,
                    seq_num_min,
                    seq_num_max,
                    now,
                    true,
                    true,
                    is_payload_protected,
                    is_submessage_protected,
                    transport_participant,
                    crypto_plugin.as_deref_mut(),
                    crypto_handles,
                    participant_security_config,
                );
            } else {
                let info_dst = InfoDestinationSubmessage::new(remote_reader_guid.prefix());
                let gap_submessage = GapSubmessage::new(
                    ENTITYID_UNKNOWN,
                    writer_id,
                    next_unsent_change_seq_num,
                    SequenceNumberSet::new(next_unsent_change_seq_num + 1, []),
                );
                send_writer_submessages_secure(
                    local_writer_guid,
                    remote_reader_guid,
                    reader_proxy.unicast_locator_list(),
                    &[&info_dst],
                    &[&gap_submessage],
                    is_submessage_protected,
                    transport_participant,
                    crypto_plugin.as_deref_mut(),
                    crypto_handles,
                    participant_security_config,
                );
            }

            reader_proxy.set_highest_sent_seq_num(next_unsent_change_seq_num);
        }
    } else if !reader_proxy.unacked_changes(seq_num_max) {
        // Idle
    } else if reader_proxy
        .heartbeat_machine()
        .is_time_for_heartbeat(now, heartbeat_period.into())
    {
        let first_sn = seq_num_min
            .unwrap_or(1)
            .max(reader_proxy.first_relevant_sample_seq_num());
        let last_sn = seq_num_max.unwrap_or(0).max(first_sn - 1);
        let heartbeat_submessage = reader_proxy
            .heartbeat_machine()
            .generate_new_heartbeat(writer_id, first_sn, last_sn, now, false);
        let info_dst = InfoDestinationSubmessage::new(remote_reader_guid.prefix());

        send_writer_submessages_secure(
            local_writer_guid,
            remote_reader_guid,
            reader_proxy.unicast_locator_list(),
            &[&info_dst],
            &[&heartbeat_submessage],
            is_submessage_protected,
            transport_participant,
            crypto_plugin.as_deref_mut(),
            crypto_handles,
            participant_security_config,
        );
    }

    // Middle-part of the state-machine - Figure 8.19 RTPS standard
    // Repairs are sent without a HEARTBEAT each; one HEARTBEAT follows the whole
    // burst. A non-final HEARTBEAT on every repaired DATA made the reader answer each
    // one with an ACKNACK, and the writer resend the whole requested set for every
    // ACKNACK: after one loss under sustained load, the repairs fed on themselves and
    // throughput collapsed.
    //
    // A repair round sends at most REPAIR_BURST_BYTES of payload (and at least one
    // change). The rest of the requests are dropped: the HEARTBEAT that ends the round
    // makes the reader request what it still misses (RTPS 2.5 §8.4.15.1). Without
    // this bound, one ACKNACK for a full history could exceed the reader's socket
    // receive buffer and lose most of the repair again.
    let mut repaired = false;
    let mut repair_bytes = 0;
    if !reader_proxy.requested_changes().is_empty() {
        while let Some(next_requested_change_seq_num) = reader_proxy.next_requested_change() {
            if repair_bytes >= REPAIR_BURST_BYTES {
                reader_proxy.clear_requested_changes();
                break;
            }
            repaired = true;
            if let Some(cache_change) = changes.iter().find(|cc| {
                cc.sequence_number == next_requested_change_seq_num
                    && next_requested_change_seq_num >= reader_proxy.first_relevant_sample_seq_num()
            }) {
                repair_bytes += cache_change.data_value.len();
                send_writer_cache_change_secure(
                    local_writer_guid,
                    reader_proxy,
                    cache_change,
                    data_max_size_serialized,
                    seq_num_min,
                    seq_num_max,
                    now,
                    true,
                    false,
                    is_payload_protected,
                    is_submessage_protected,
                    transport_participant,
                    crypto_plugin.as_deref_mut(),
                    crypto_handles,
                    participant_security_config,
                );
            } else {
                let info_dst = InfoDestinationSubmessage::new(remote_reader_guid.prefix());
                let gap_submessage = GapSubmessage::new(
                    ENTITYID_UNKNOWN,
                    writer_id,
                    next_requested_change_seq_num,
                    SequenceNumberSet::new(next_requested_change_seq_num + 1, []),
                );
                send_writer_submessages_secure(
                    local_writer_guid,
                    remote_reader_guid,
                    reader_proxy.unicast_locator_list(),
                    &[&info_dst],
                    &[&gap_submessage],
                    is_submessage_protected,
                    transport_participant,
                    crypto_plugin.as_deref_mut(),
                    crypto_handles,
                    participant_security_config,
                );
            }
        }
    }

    // Fragment repairs share the round's budget and its closing HEARTBEAT, which
    // makes the reader send a NACK_FRAG for what it still misses.
    if !reader_proxy.requested_fragments().is_empty() {
        while let Some((change_seq_num, request_fragment_number)) =
            reader_proxy.next_requested_fragment()
        {
            if repair_bytes >= REPAIR_BURST_BYTES {
                reader_proxy.clear_requested_fragments();
                break;
            }
            repaired = true;
            if let Some(cache_change) = changes.iter().find(|cc| {
                cc.sequence_number == change_seq_num
                    && change_seq_num >= reader_proxy.first_relevant_sample_seq_num()
            }) {
                repair_bytes += data_max_size_serialized;
                let encoded_payload_pair =
                    if is_payload_protected && !cache_change.data_value.is_empty() {
                        let Some(crypto) = crypto_plugin.as_deref_mut() else {
                            continue;
                        };
                        match super::crypto_methods::encode_payload(
                            cache_change.data_value.as_ref(),
                            local_writer_guid,
                            crypto,
                            crypto_handles,
                        ) {
                            Some(pair) => Some(pair),
                            None => continue,
                        }
                    } else {
                        None
                    };
                let (payload, extra_inline_qos): (&[u8], &[u8]) = match &encoded_payload_pair {
                    Some((enc, qos)) => (enc.as_slice(), qos.as_slice()),
                    None => (cache_change.data_value.as_ref(), &[]),
                };
                let number_of_fragments = payload.len().div_ceil(data_max_size_serialized);
                let request_fragment_number = request_fragment_number as usize;
                if (1..=number_of_fragments).contains(&request_fragment_number)
                    && cache_change.inline_qos.kind == ChangeKind::Alive
                {
                    let fragment_number = request_fragment_number - 1;
                    let inline_qos_flag = fragment_number == 0;
                    let start = fragment_number * data_max_size_serialized;
                    let end = core::cmp::min(
                        (fragment_number + 1) * data_max_size_serialized,
                        payload.len(),
                    );
                    let mut data_frag = DataFragSubmessageWrite::new(
                        inline_qos_flag,
                        false,
                        false,
                        remote_reader_guid.entity_id(),
                        writer_id,
                        cache_change.sequence_number,
                        request_fragment_number as u32,
                        1,
                        data_max_size_serialized as u16,
                        payload.len() as u32,
                        cache_change.inline_qos,
                        &payload[start..end],
                    );
                    if inline_qos_flag && !extra_inline_qos.is_empty() {
                        data_frag = data_frag.with_extra_inline_qos(extra_inline_qos);
                    }
                    let info_dst = InfoDestinationSubmessage::new(remote_reader_guid.prefix());
                    let info_timestamp =
                        InfoTimestampSubmessage::new(false, cache_change.source_timestamp.into());

                    send_writer_submessages_secure(
                        local_writer_guid,
                        remote_reader_guid,
                        reader_proxy.unicast_locator_list(),
                        &[&info_dst, &info_timestamp],
                        &[&data_frag],
                        is_submessage_protected,
                        transport_participant,
                        crypto_plugin.as_deref_mut(),
                        crypto_handles,
                        participant_security_config,
                    );
                }
            } else {
                let info_dst = InfoDestinationSubmessage::new(remote_reader_guid.prefix());
                let gap_submessage = GapSubmessage::new(
                    ENTITYID_UNKNOWN,
                    writer_id,
                    change_seq_num,
                    SequenceNumberSet::new(change_seq_num + 1, []),
                );
                send_writer_submessages_secure(
                    local_writer_guid,
                    remote_reader_guid,
                    reader_proxy.unicast_locator_list(),
                    &[&info_dst],
                    &[&gap_submessage],
                    is_submessage_protected,
                    transport_participant,
                    crypto_plugin.as_deref_mut(),
                    crypto_handles,
                    participant_security_config,
                );
            }
        }
    }
    if repaired {
        let first_sn = seq_num_min
            .unwrap_or(1)
            .max(reader_proxy.first_relevant_sample_seq_num());
        let last_sn = seq_num_max.unwrap_or(0).max(first_sn - 1);
        let heartbeat = reader_proxy
            .heartbeat_machine()
            .generate_new_heartbeat(writer_id, first_sn, last_sn, now, false);
        let info_dst = InfoDestinationSubmessage::new(remote_reader_guid.prefix());
        send_writer_submessages_secure(
            local_writer_guid,
            remote_reader_guid,
            reader_proxy.unicast_locator_list(),
            &[&info_dst],
            &[&heartbeat],
            is_submessage_protected,
            transport_participant,
            crypto_plugin,
            crypto_handles,
            participant_security_config,
        );
    }
}

#[expect(dead_code)]
pub(crate) fn write_stateful_reader_messages(
    reader: &mut DataReaderEntity<RtpsStatefulReader>,
    transport_participant: &mut impl crate::transport::interface::RtpsParticipant,
) {
    let empty_handles = super::crypto_methods::CryptoHandles::<()>::default();
    write_stateful_reader_messages_secure(
        reader,
        false,
        transport_participant,
        None,
        &empty_handles,
        None,
    );
}

pub(crate) fn write_stateful_reader_messages_secure<Crypto: Cryptographic>(
    reader: &mut DataReaderEntity<RtpsStatefulReader>,
    is_submessage_protected: bool,
    transport_participant: &mut impl crate::transport::interface::RtpsParticipant,
    mut crypto_plugin: Option<&mut Crypto>,
    crypto_handles: &super::crypto_methods::CryptoHandles<Crypto>,
    participant_security_config: Option<&ParticipantSecurityConfig>,
) {
    let reader_guid = reader.transport_reader.guid();
    for writer_proxy in reader.transport_reader.matched_writers_mut() {
        if writer_proxy.must_send_acknacks() {
            writer_proxy.set_must_send_acknacks(false);
            writer_proxy.increment_acknack_count();

            let remote_writer_guid = writer_proxy.remote_writer_guid();
            let info_dst_submessage = InfoDestinationSubmessage::new(remote_writer_guid.prefix());

            let base = writer_proxy.available_changes_max() + 1;
            let window_end = base.saturating_add(MAX_OUT_OF_ORDER_WINDOW);

            // Report missing changes excluding those where we have received at least one fragment
            let missing_changes = writer_proxy
                .missing_changes()
                .take_while(|&sn| sn < window_end)
                .filter(|x| {
                    !writer_proxy
                        .frag_buffer()
                        .iter()
                        .any(|f| &f.writer_sn() == x)
                });
            let acknack_submessage = AckNackSubmessage::new(
                true,
                reader_guid.entity_id(),
                remote_writer_guid.entity_id(),
                SequenceNumberSet::new(base, missing_changes),
                writer_proxy.acknack_count(),
            );

            // One NACK_FRAG per partly received change in the window, each with its own
            // count: the writer ignores a NACK_FRAG whose count isn't above the last one.
            // Asking only for the first such change left the others waiting a HEARTBEAT
            // round trip each, and throughput collapsed with small fragments.
            let fragment_requests: Vec<(i64, FragmentNumberSet)> = writer_proxy
                .missing_changes()
                .take_while(|&sn| sn < window_end)
                .filter_map(|sn| {
                    let mut missing = writer_proxy.missing_fragments(sn).peekable();
                    let base = *missing.peek()?;
                    Some((sn, FragmentNumberSet::new(base, missing)))
                })
                .collect();
            let nack_frag_submessages: Vec<NackFragSubmessage> = fragment_requests
                .into_iter()
                .map(|(writer_sn, fragment_number_state)| {
                    writer_proxy.increment_nack_frag_count();
                    NackFragSubmessage::new(
                        reader_guid.entity_id(),
                        remote_writer_guid.entity_id(),
                        writer_sn,
                        fragment_number_state,
                        writer_proxy.nack_frag_count(),
                    )
                })
                .collect();

            let mut submessages: Vec<&(dyn Submessage + Send)> = vec![&acknack_submessage];
            submessages.extend(
                nack_frag_submessages
                    .iter()
                    .map(|s| s as &(dyn Submessage + Send)),
            );
            send_reader_submessages_secure(
                reader_guid,
                remote_writer_guid,
                writer_proxy.unicast_locator_list(),
                &[&info_dst_submessage],
                &submessages,
                is_submessage_protected,
                transport_participant,
                crypto_plugin.as_deref_mut(),
                crypto_handles,
                participant_security_config,
            );
        }
    }
}

fn rtps_protection_ok(
    participant_config: Option<&ParticipantSecurityConfig>,
    entity_id: crate::transport::types::EntityId,
    was_rtps_protected: bool,
) -> bool {
    if was_rtps_protected {
        return true;
    }
    let Some(cfg) = participant_config else {
        return true;
    };
    if super::crypto_methods::is_bootstrapping_entity(entity_id) {
        !cfg.is_rtps_psk_protected
    } else {
        !cfg.is_rtps_axk_protected && !cfg.is_rtps_psk_protected
    }
}

struct FinishedGroupCoherentSet {
    pub_guid: Guid,
    group_sn: Option<crate::rtps::types::SequenceNumber>,
}

fn writers_of_pub<'a>(
    data_reader_list: &'a [crate::dcps::dcps_domain_participant::user_defined_data_reader::UserDefinedDataReader],
    pub_guid: Guid,
) -> impl Iterator<Item = Guid> + 'a {
    data_reader_list
        .iter()
        .flat_map(|r| r.transport_reader.matched_writers())
        .filter(move |other| {
            Guid::new(
                other.remote_writer_guid().prefix(),
                other.remote_group_entity_id(),
            ) == pub_guid
        })
        .map(|other| other.remote_writer_guid())
}

fn find_finished_group_coherent_set(
    data_reader_list: &mut [crate::dcps::dcps_domain_participant::user_defined_data_reader::UserDefinedDataReader],
) -> Option<FinishedGroupCoherentSet> {
    for r_idx in 0..data_reader_list.len() {
        for mw_idx in 0..data_reader_list[r_idx]
            .transport_reader
            .matched_writers()
            .len()
        {
            let mw = &data_reader_list[r_idx].transport_reader.matched_writers()[mw_idx];
            let pub_guid = Guid::new(
                mw.remote_writer_guid().prefix(),
                mw.remote_group_entity_id(),
            );
            let mw_guid = mw.remote_writer_guid();

            // Only evaluate each publisher once (when encountering its first matched writer)
            let is_first_for_pub = data_reader_list
                .iter()
                .flat_map(|r| r.transport_reader.matched_writers())
                .find(|other| {
                    Guid::new(
                        other.remote_writer_guid().prefix(),
                        other.remote_group_entity_id(),
                    ) == pub_guid
                })
                .map(|other| other.remote_writer_guid())
                == Some(mw_guid);

            if !is_first_for_pub {
                continue;
            }

            let has_group_coherent_set = data_reader_list.iter().any(|r| {
                r.available_changes().any(|c| {
                    writers_of_pub(data_reader_list, pub_guid).any(|w| w == c.writer_guid)
                        && c.group_coherent_set.is_some()
                        && c.group_coherent_set != Some(SEQUENCENUMBER_UNKNOWN)
                })
            });

            if has_group_coherent_set {
                let min_group_sn = data_reader_list
                    .iter()
                    .flat_map(|r| r.available_changes())
                    .filter(|c| {
                        writers_of_pub(data_reader_list, pub_guid).any(|w| w == c.writer_guid)
                    })
                    .filter_map(|c| c.group_coherent_set)
                    .filter(|&sn| sn != SEQUENCENUMBER_UNKNOWN)
                    .min();

                let Some(group_sn) = min_group_sn else {
                    continue;
                };

                let all_finished = writers_of_pub(data_reader_list, pub_guid).all(|w| {
                    data_reader_list.iter().any(|r| {
                        r.available_changes().any(|c| {
                            c.writer_guid == w
                                && ((c.group_coherent_set == Some(group_sn)
                                    && c.data_value.is_empty())
                                    || c.group_coherent_set == Some(SEQUENCENUMBER_UNKNOWN)
                                    || c.group_coherent_set > Some(group_sn))
                        }) || (r
                            .available_changes()
                            .any(|c| c.writer_guid == w && c.group_coherent_set == Some(group_sn))
                            && r.available_changes().any(|c| {
                                c.writer_guid == w
                                    && (c.group_coherent_set.is_some()
                                        && c.group_coherent_set != Some(group_sn)
                                        || c.group_coherent_set.is_none())
                            }))
                    })
                });

                if all_finished {
                    return Some(FinishedGroupCoherentSet {
                        pub_guid,
                        group_sn: Some(group_sn),
                    });
                }
            } else {
                // Standard PID_COHERENT_SET (per-writer)
                // First, prune any incomplete coherent sets from late discovery
                for r in data_reader_list.iter_mut() {
                    for mw_idx in 0..r.transport_reader.matched_writers().len() {
                        let mw = &r.transport_reader.matched_writers()[mw_idx];
                        if Guid::new(
                            mw.remote_writer_guid().prefix(),
                            mw.remote_group_entity_id(),
                        ) != pub_guid
                        {
                            continue;
                        }
                        let w = mw.remote_writer_guid();
                        let earliest_coherent_set = r
                            .available_changes()
                            .filter(|c| c.writer_guid == w)
                            .filter_map(|c| c.coherent_set)
                            .filter(|&sn| sn != SEQUENCENUMBER_UNKNOWN)
                            .min();

                        if let Some(sn) = earliest_coherent_set {
                            // Stale empty delimiters strictly before earliest_coherent_set are discarded
                            r.retain_available_changes(|c| {
                                !(c.writer_guid == w
                                    && c.data_value.is_empty()
                                    && c.sequence_number < sn)
                            });

                            let has_first_sample = r
                                .available_changes()
                                .any(|c| c.writer_guid == w && c.sequence_number == sn);
                            let end_sn = r
                                .available_changes()
                                .filter(|c| {
                                    c.writer_guid == w
                                        && c.sequence_number > sn
                                        && (c.data_value.is_empty()
                                            || c.coherent_set == Some(SEQUENCENUMBER_UNKNOWN))
                                })
                                .map(|c| c.sequence_number)
                                .min();
                            let has_subsequent = r.available_changes().any(|c| {
                                c.writer_guid == w
                                    && c.sequence_number > sn
                                    && (c.coherent_set.is_some() && c.coherent_set != Some(sn)
                                        || (c.coherent_set.is_none() && !c.data_value.is_empty()))
                            });

                            if !has_first_sample && (end_sn.is_some() || has_subsequent) {
                                r.retain_available_changes(|c| {
                                    if c.writer_guid == w {
                                        if c.coherent_set == Some(sn) {
                                            return false;
                                        }
                                        if let Some(esn) = end_sn {
                                            if c.sequence_number <= esn && c.data_value.is_empty() {
                                                return false;
                                            }
                                        }
                                    }
                                    true
                                });
                            }
                        }
                    }
                }

                // Now check if all pub_writers have a finished coherent set
                let mut any_writer = false;
                let all_ready = writers_of_pub(data_reader_list, pub_guid).all(|w| {
                    any_writer = true;
                    let Some(r) = data_reader_list.iter().find(|r| {
                        r.transport_reader
                            .matched_writers()
                            .iter()
                            .any(|mw| mw.remote_writer_guid() == w)
                    }) else {
                        return false;
                    };

                    let earliest_coherent_set = r
                        .available_changes()
                        .filter(|c| c.writer_guid == w)
                        .filter_map(|c| c.coherent_set)
                        .filter(|&sn| sn != SEQUENCENUMBER_UNKNOWN)
                        .min();

                    let Some(sn) = earliest_coherent_set else {
                        return false;
                    };

                    let end_sn = r
                        .available_changes()
                        .filter(|c| {
                            c.writer_guid == w
                                && c.sequence_number > sn
                                && (c.data_value.is_empty()
                                    || c.coherent_set == Some(SEQUENCENUMBER_UNKNOWN))
                        })
                        .map(|c| c.sequence_number)
                        .min();

                    let has_this = r
                        .available_changes()
                        .any(|c| c.writer_guid == w && c.coherent_set == Some(sn));
                    let has_other = r.available_changes().any(|c| {
                        c.writer_guid == w
                            && c.sequence_number > sn
                            && c.coherent_set.is_some()
                            && c.coherent_set != Some(sn)
                    });

                    (has_other || end_sn.is_some()) && has_this
                });

                if all_ready && any_writer {
                    return Some(FinishedGroupCoherentSet {
                        pub_guid,
                        group_sn: None,
                    });
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::{
        infrastructure::qos::DataWriterQos,
        rtps::types::{DurabilityKind, ReaderProxy},
        rtps_messages::submessage_elements::ParameterListWrite,
        transport::{
            interface::{RtpsParticipant, Write},
            types::{ENTITYID_UNKNOWN, EntityId, Guid, Locator},
        },
    };

    #[derive(Debug, PartialEq, Eq)]
    enum RecordedSubmessage {
        DataFrag,
        Data,
        Gap,
        Heartbeat,
        /// The change, the requested fragments and the count.
        NackFrag(i64, Vec<u32>, i32),
        Other,
    }

    struct MockTransportWriter<'a> {
        submessages: &'a Mutex<Vec<RecordedSubmessage>>,
        buffer: Vec<u8>,
    }

    impl Write for MockTransportWriter<'_> {
        fn write(&mut self, buf: &[u8]) {
            self.buffer.extend_from_slice(buf);
        }
        fn flush(&mut self) {
            if self.buffer.is_empty() {
                return;
            }
            let message = RtpsMessageRead::try_from(self.buffer.as_slice()).unwrap();
            for submessage in message.submessages() {
                let rec = match submessage {
                    RtpsSubmessageReadKind::DataFrag(_) => RecordedSubmessage::DataFrag,
                    RtpsSubmessageReadKind::Data(_) => RecordedSubmessage::Data,
                    RtpsSubmessageReadKind::Gap(_) => RecordedSubmessage::Gap,
                    RtpsSubmessageReadKind::Heartbeat(_) => RecordedSubmessage::Heartbeat,
                    RtpsSubmessageReadKind::NackFrag(n) => RecordedSubmessage::NackFrag(
                        n.writer_sn(),
                        n.fragment_number_state().set().collect(),
                        n.count(),
                    ),
                    _ => RecordedSubmessage::Other,
                };
                self.submessages.lock().unwrap().push(rec);
            }
            self.buffer.clear();
        }
    }

    /// Records the submessages a writer sends.
    #[derive(Default)]
    struct MockTransport {
        submessages: Mutex<Vec<RecordedSubmessage>>,
    }

    impl MockTransport {
        /// The submessages sent, without the INFO_DST and INFO_TS ones.
        fn sent(&self) -> Vec<RecordedSubmessage> {
            core::mem::take(&mut *self.submessages.lock().unwrap())
                .into_iter()
                .filter(|s| *s != RecordedSubmessage::Other)
                .collect()
        }
    }

    impl RtpsParticipant for MockTransport {
        type Writer<'a> = MockTransportWriter<'a>;

        fn guid(&self) -> Guid {
            Guid::new([1; 12], ENTITYID_UNKNOWN)
        }

        fn default_unicast_locator_list(&self) -> &[Locator] {
            &[]
        }

        fn metatraffic_unicast_locator_list(&self) -> &[Locator] {
            &[]
        }

        fn metatraffic_multicast_locator_list(&self) -> &[Locator] {
            &[]
        }

        fn default_multicast_locator_list(&self) -> &[Locator] {
            &[]
        }

        fn fragment_size(&self) -> usize {
            500
        }

        fn writer<'a>(&'a mut self, _locator: &'a [Locator]) -> Self::Writer<'a> {
            MockTransportWriter {
                submessages: &self.submessages,
                buffer: Vec::new(),
            }
        }

        async fn read(&mut self) -> &[u8] {
            &[]
        }
    }

    const WRITER_ID: EntityId = EntityId::new([1; 3], 1);
    const READER_ID: EntityId = EntityId::new([2; 3], 2);
    const READER_GUID_PREFIX: [u8; 12] = [2; 12];

    /// A reliable stateful writer with one matched reliable reader.
    fn reliable_writer(data_max_size_serialized: usize) -> DataWriterEntity<RtpsStatefulWriter> {
        let guid = Guid::new([1; 12], WRITER_ID);
        let mut writer = DataWriterEntity::new(
            InstanceHandle::new([1; 16]),
            RtpsStatefulWriter::new(guid, data_max_size_serialized),
            "topic".into(),
            DataWriterQos::default(),
            KeyHolderType::default(),
        );
        writer.add_matched_reader(ReaderProxy {
            remote_reader_guid: Guid::new(READER_GUID_PREFIX, READER_ID),
            remote_group_entity_id: ENTITYID_UNKNOWN,
            reliability_kind: ReliabilityKind::Reliable,
            durability_kind: DurabilityKind::Volatile,
            unicast_locator_list: vec![],
            multicast_locator_list: vec![],
            expects_inline_qos: false,
        });
        writer
    }

    fn change(sequence_number: i64, len: usize) -> CacheChangeWrite {
        CacheChangeWrite {
            writer_guid: Guid::new([1; 12], WRITER_ID),
            sequence_number,
            inline_qos: ParameterListWrite {
                kind: ChangeKind::Alive,
                instance_handle: Some([10; 16]),
                original_writer_info: None,
                coherent_set: None,
                group_coherent_set: None,
                group_seq_num: None,
                writer_group_info: None,
            },
            source_timestamp: Time::new(0, 0).into(),
            data_value: vec![8; len].into(),
        }
    }

    /// The reader acknowledges up to `base - 1` and asks for `missing`.
    fn acknack(
        writer: &mut DataWriterEntity<RtpsStatefulWriter>,
        base: i64,
        missing: impl IntoIterator<Item = i64>,
        count: i32,
    ) {
        let acknack = AckNackSubmessage::new(
            true,
            READER_ID,
            WRITER_ID,
            SequenceNumberSet::new(base, missing),
            count,
        );
        writer
            .transport_writer
            .on_acknack_submessage_received(&acknack, READER_GUID_PREFIX);
    }

    #[test]
    fn repair_burst_is_followed_by_a_single_heartbeat() {
        let mut writer = reliable_writer(500);
        for sequence_number in 1..=5 {
            // One small sample and one fragmented one among the repaired.
            let len = if sequence_number == 3 { 1300 } else { 10 };
            writer.add_change(change(sequence_number, len));
        }
        write_stateful_writer_messages(&mut writer, Time::new(1, 0), &mut MockTransport::default());

        // The reader lost 2, 3 and 4.
        acknack(&mut writer, 2, [2, 3, 4], 1);
        let mut transport = MockTransport::default();
        write_stateful_writer_messages(&mut writer, Time::new(1, 0), &mut transport);

        // Every requested change is resent, then one HEARTBEAT: a HEARTBEAT on each
        // repaired DATA would draw an ACKNACK per DATA from the reader.
        use RecordedSubmessage::*;
        assert_eq!(
            transport.sent(),
            [Data, DataFrag, DataFrag, DataFrag, Data, Heartbeat]
        );
    }

    fn count(sent: &[RecordedSubmessage], kind: RecordedSubmessage) -> usize {
        sent.iter().filter(|s| **s == kind).count()
    }

    #[test]
    fn fragment_repair_round_is_bounded_and_ends_with_a_heartbeat() {
        let data_max_size_serialized = 500;
        let mut writer = reliable_writer(data_max_size_serialized);
        // 400 fragments of 500 bytes.
        writer.add_change(change(1, 200_000));
        write_stateful_writer_messages(&mut writer, Time::new(1, 0), &mut MockTransport::default());

        // The reader misses 256 fragments, 128 kB.
        let nackfrag = NackFragSubmessage::new(
            READER_ID,
            WRITER_ID,
            1,
            FragmentNumberSet::new(1, 1..=256),
            1,
        );
        writer
            .transport_writer
            .on_nack_frag_submessage_received(&nackfrag, READER_GUID_PREFIX);
        let mut repair = MockTransport::default();
        write_stateful_writer_messages(&mut writer, Time::new(1, 0), &mut repair);
        let sent = repair.sent();
        assert_eq!(
            count(&sent, RecordedSubmessage::DataFrag),
            REPAIR_BURST_BYTES.div_ceil(data_max_size_serialized)
        );
        assert_eq!(sent.last(), Some(&RecordedSubmessage::Heartbeat));

        // The rest were dropped, not left queued for the next send.
        let mut later = MockTransport::default();
        write_stateful_writer_messages(&mut writer, Time::new(1, 0), &mut later);
        assert_eq!(count(&later.sent(), RecordedSubmessage::DataFrag), 0);
    }

    #[test]
    fn repair_round_is_bounded() {
        let mut writer = reliable_writer(65000);
        for sequence_number in 1..=10 {
            writer.add_change(change(sequence_number, 20_000));
        }
        write_stateful_writer_messages(&mut writer, Time::new(1, 0), &mut MockTransport::default());

        // The reader lost everything: 200 kB requested at once.
        acknack(&mut writer, 1, 1..=10, 1);
        let mut repair = MockTransport::default();
        write_stateful_writer_messages(&mut writer, Time::new(1, 0), &mut repair);

        // 64 KiB worth (four changes of 20 kB), then the HEARTBEAT that makes the reader
        // ask for the rest.
        let sent = repair.sent();
        assert_eq!(count(&sent, RecordedSubmessage::Data), 4);
        assert_eq!(count(&sent, RecordedSubmessage::Heartbeat), 1);

        // The rest were dropped, not left queued for the next send.
        let mut later = MockTransport::default();
        write_stateful_writer_messages(&mut writer, Time::new(1, 0), &mut later);
        assert_eq!(count(&later.sent(), RecordedSubmessage::Data), 0);
    }

    fn data_frag(writer_sn: i64, start: u32, count: u16) -> DataFragSubmessage {
        use crate::rtps_messages::{
            overall_structure::Endianness, submessage_elements::SerializedDataFragment,
        };
        let payload = [7u8; 300];
        let range = (start as usize - 1) * 100..(start as usize - 1 + count as usize) * 100;
        DataFragSubmessage::new(
            Endianness::LittleEndian,
            false,
            false,
            false,
            READER_ID,
            WRITER_ID,
            writer_sn,
            start,
            count,
            100,
            300,
            alloc::sync::Arc::from([]),
            SerializedDataFragment::from(&payload[range]),
        )
    }

    #[test]
    fn every_partly_received_change_gets_a_nack_frag() {
        use crate::{infrastructure::qos::DataReaderQos, rtps::types::WriterProxy};
        let mut reader = DataReaderEntity::new(
            InstanceHandle::new([2; 16]),
            DataReaderQos::default(),
            "topic".into(),
            RtpsStatefulReader::new(
                Guid::new(READER_GUID_PREFIX, READER_ID),
                ReliabilityKind::Reliable,
            ),
        );
        let _ = reader.transport_reader.add_matched_writer(&WriterProxy {
            remote_writer_guid: Guid::new([1; 12], WRITER_ID),
            remote_group_entity_id: ENTITYID_UNKNOWN,
            reliability_kind: ReliabilityKind::Reliable,
            durability_kind: DurabilityKind::Volatile,
            unicast_locator_list: vec![],
            multicast_locator_list: vec![],
        });
        let proxy = &mut reader.transport_reader.matched_writers_mut()[0];
        // Three changes of three 100-byte fragments each.
        proxy.push_data_frag(data_frag(1, 1, 1));
        proxy.push_data_frag(data_frag(1, 3, 1));
        proxy.push_data_frag(data_frag(2, 2, 1));
        // One DATA_FRAG carrying fragments 1 and 2.
        proxy.push_data_frag(data_frag(3, 1, 2));
        proxy.missing_changes_update(4);
        proxy.set_must_send_acknacks(true);

        let mut transport = MockTransport::default();
        write_stateful_reader_messages(&mut reader, &mut transport);

        let nack_frags: Vec<_> = transport
            .sent()
            .into_iter()
            .filter(|s| matches!(s, RecordedSubmessage::NackFrag(..)))
            .collect();
        assert_eq!(
            nack_frags,
            [
                RecordedSubmessage::NackFrag(1, vec![2], 1),
                RecordedSubmessage::NackFrag(2, vec![1, 3], 2),
                RecordedSubmessage::NackFrag(3, vec![3], 3),
            ]
        );
    }
}
