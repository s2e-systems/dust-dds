use alloc::{string::String, sync::Arc};

use crate::{
    builtin_topics::{
        DCPS_PARTICIPANT, DCPS_PARTICIPANT_MESSAGE, DCPS_PARTICIPANT_MESSAGE_SECURE,
        DCPS_PARTICIPANT_STATELESS_MESSAGE, DCPS_PARTICIPANT_VOLATILE_MESSAGE_SECURE,
        DCPS_PARTICIPANTS_SECURE, DCPS_PUBLICATION, DCPS_PUBLICATIONS_SECURE, DCPS_SUBSCRIPTION,
        DCPS_SUBSCRIPTIONS_SECURE, DCPS_TOPIC,
    },
    dcps::{
        dcps_domain_participant::{
            builtin_constants::{TYPE_LOOKUP_REPLY_TOPIC_NAME, TYPE_LOOKUP_REQUEST_TOPIC_NAME},
            crypto_methods::{CryptoHandles, collect_crypto_properties},
            participant_entity::{BUILT_IN_TOPIC_NAME_LIST, DcpsDomainParticipant},
            user_defined_data_reader::UserDefinedDataReader,
        },
        listeners::{
            data_reader_listener::DcpsDataReaderListener,
            subscriber_listener::DcpsSubscriberListener,
        },
        status_mask::StatusMask,
    },
    infrastructure::{
        error::{DdsError, DdsResult},
        instance::InstanceHandle,
        qos::{DataReaderQos, QosKind, SubscriberQos},
        qos_policy::{PresentationQosPolicyAccessScopeKind, ReliabilityQosPolicyKind},
        time::Time,
    },
    rtps::{
        stateful_reader::RtpsStatefulReader,
        types::{ReliabilityKind, TopicKind},
    },
    runtime::Spawner,
    security::plugins::{
        access_control::AccessControl,
        cryptographic::{Cryptographic, RegisterLocalDatareaderOut},
    },
    transport::types::{EntityId, Guid, USER_DEFINED_READER_NO_KEY, USER_DEFINED_READER_WITH_KEY},
};

impl DcpsDomainParticipant {
    #[expect(clippy::too_many_arguments)]
    #[tracing::instrument(skip(
        self,
        dcps_listener,
        spawner,
        transport_participant,
        access_control_plugin,
        permissions_handle,
        remote_handles,
        crypto_plugin,
        crypto_handles
    ))]
    pub fn create_data_reader<
        Auth: crate::security::plugins::authentication::Authentication,
        Access: AccessControl,
        Crypto: Cryptographic,
    >(
        &mut self,
        subscriber_handle: &InstanceHandle,
        topic_name: String,
        qos: QosKind<DataReaderQos>,
        dcps_listener: Option<DcpsDataReaderListener>,
        listener_mask: StatusMask,
        spawner: &impl Spawner,
        now: Time,
        enable_type_information: bool,
        transport_participant: &mut impl crate::transport::interface::RtpsParticipant,
        mut access_control_plugin: Option<&mut Access>,
        permissions_handle: Option<&Access::PermissionsHandle>,
        remote_handles: &[crate::dcps::dcps_domain_participant::security_methods::RemoteParticipantSecurityHandles<Auth, Access>],
        mut crypto_plugin: Option<&mut Crypto>,
        crypto_handles: &mut CryptoHandles<Crypto>,
    ) -> DdsResult<InstanceHandle> {
        let topic = if let Some(content_filtered_topic) = self
            .domain_participant
            .content_filtered_topic_list
            .iter()
            .find(|x| x.topic_name.as_ref() == topic_name.as_str())
        {
            let Some(topic) = self
                .domain_participant
                .locally_created_topic_list
                .iter()
                .find(|x| x.topic_name == content_filtered_topic.related_topic_name)
            else {
                return Err(DdsError::AlreadyDeleted);
            };
            topic
        } else {
            let Some(topic) = self
                .domain_participant
                .locally_created_topic_list
                .iter()
                .find(|x| x.topic_name.as_ref() == topic_name.as_str())
            else {
                return Err(DdsError::AlreadyDeleted);
            };
            topic
        };

        let actual_topic_name = topic.topic_name.clone();
        let topic_kind = self
            .domain_participant
            .type_register
            .get_dynamic_type(&topic.type_information.complete.typeid_with_size.type_id)
            .map(|dt| TopicKind::from(&dt))
            .unwrap_or(TopicKind::NoKey);

        let Some(subscriber) = self
            .domain_participant
            .user_defined_subscriber_list
            .iter_mut()
            .find(|x| &x.subscriber_entity.instance_handle == subscriber_handle)
        else {
            return Err(DdsError::AlreadyDeleted);
        };

        let qos = match qos {
            QosKind::Default => subscriber.default_data_reader_qos.clone(),
            QosKind::Specific(q) => {
                if q.is_consistent().is_ok() {
                    q
                } else {
                    return Err(DdsError::InconsistentPolicy);
                }
            }
        };

        let entity_kind = match topic_kind {
            TopicKind::NoKey => USER_DEFINED_READER_NO_KEY,
            TopicKind::WithKey => USER_DEFINED_READER_WITH_KEY,
        };
        let entity_id = EntityId::new(
            [
                subscriber.subscriber_entity.instance_handle[12],
                self.reader_counter.to_ne_bytes()[0],
                self.reader_counter.to_ne_bytes()[1],
            ],
            entity_kind,
        );
        let reader_handle = InstanceHandle::new([
            self.domain_participant.instance_handle[0],
            self.domain_participant.instance_handle[1],
            self.domain_participant.instance_handle[2],
            self.domain_participant.instance_handle[3],
            self.domain_participant.instance_handle[4],
            self.domain_participant.instance_handle[5],
            self.domain_participant.instance_handle[6],
            self.domain_participant.instance_handle[7],
            self.domain_participant.instance_handle[8],
            self.domain_participant.instance_handle[9],
            self.domain_participant.instance_handle[10],
            self.domain_participant.instance_handle[11],
            entity_id.entity_key()[0],
            entity_id.entity_key()[1],
            entity_id.entity_key()[2],
            entity_id.entity_kind(),
        ]);
        let guid_prefix = Guid::from(*self.domain_participant.instance_handle.as_ref()).prefix();
        let guid = Guid::new(guid_prefix, entity_id);

        let security_config = if let (Some(ac), Some(perm_handle)) =
            (access_control_plugin.as_deref_mut(), permissions_handle)
        {
            ac.check_create_datareader(
                perm_handle,
                self.domain_participant.domain_id,
                &actual_topic_name,
                &qos,
                &subscriber.subscriber_entity.qos.partition,
                &qos.data_tags,
            )
            .map_err(|_| DdsError::NotAllowedBySecurity)?;
            let mut endpoint_security_config = ac
                .get_datareader_security_config(
                    perm_handle,
                    &actual_topic_name,
                    &subscriber.subscriber_entity.qos.partition,
                    &qos.data_tags,
                )
                .map_err(|_| DdsError::NotAllowedBySecurity)?;
            // Section 9.8.9.4: Register local DataReader when submessage or payload is protected.
            if endpoint_security_config.is_submessage_protected
                || endpoint_security_config.is_payload_protected
            {
                if let (Some(crypto), Some(local_participant_crypto)) = (
                    crypto_plugin.as_deref_mut(),
                    crypto_handles.local_participant.as_ref(),
                ) {
                    let props = collect_crypto_properties(
                        &qos.property.value,
                        &endpoint_security_config.ac_endpoint_properties,
                    );
                    let RegisterLocalDatareaderOut {
                        datareader_crypto_handle,
                        adjusted_algorithm_info,
                    } = crypto
                        .register_local_datareader(
                            local_participant_crypto,
                            &props,
                            &endpoint_security_config,
                            guid,
                        )
                        .map_err(|_| DdsError::NotAllowedBySecurity)?;
                    endpoint_security_config.algorithm_info = adjusted_algorithm_info;
                    crypto_handles
                        .local_user_readers
                        .push((guid, datareader_crypto_handle));
                }
            }
            Some(endpoint_security_config)
        } else {
            None
        };

        self.reader_counter += 1;
        let reliablity_kind = match qos.reliability.kind {
            ReliabilityQosPolicyKind::BestEffort => ReliabilityKind::BestEffort,
            ReliabilityQosPolicyKind::Reliable => ReliabilityKind::Reliable,
        };

        let transport_reader = RtpsStatefulReader::new(guid, reliablity_kind);

        let listener_sender = dcps_listener.map(|l| l.spawn(spawner));
        let data_reader = UserDefinedDataReader::new(
            reader_handle,
            qos,
            Arc::from(topic_name),
            listener_sender,
            listener_mask,
            transport_reader,
            security_config,
        );

        let data_reader_handle = data_reader.instance_handle;

        subscriber.data_reader_list.push(data_reader);

        if subscriber.subscriber_entity.enabled
            && subscriber
                .subscriber_entity
                .qos
                .entity_factory
                .autoenable_created_entities
        {
            self.enable_data_reader(
                subscriber_handle,
                &data_reader_handle,
                now,
                enable_type_information,
                transport_participant,
                access_control_plugin,
                permissions_handle,
                remote_handles,
                crypto_plugin,
                crypto_handles,
            )?;
        }
        Ok(data_reader_handle)
    }

    #[tracing::instrument(skip(self, transport_participant, crypto_plugin, crypto_handles))]
    pub fn delete_data_reader<Crypto: Cryptographic>(
        &mut self,
        subscriber_handle: &InstanceHandle,
        datareader_handle: &InstanceHandle,
        now: Time,
        transport_participant: &mut impl crate::transport::interface::RtpsParticipant,
        crypto_plugin: Option<&mut Crypto>,
        crypto_handles: &mut CryptoHandles<Crypto>,
    ) -> DdsResult<()> {
        let Some(subscriber) = self
            .domain_participant
            .user_defined_subscriber_list
            .iter_mut()
            .find(|x| &x.subscriber_entity.instance_handle == subscriber_handle)
        else {
            return Err(DdsError::AlreadyDeleted);
        };

        if let Some(index) = subscriber
            .data_reader_list
            .iter()
            .position(|x| &x.instance_handle == datareader_handle)
        {
            let data_reader = subscriber.data_reader_list.remove(index);
            if let Some(crypto) = crypto_plugin {
                Self::unregister_local_user_reader_crypto(
                    data_reader.transport_reader.guid(),
                    crypto,
                    crypto_handles,
                );
            }
            self.announce_deleted_data_reader(data_reader, now, transport_participant);
        } else {
            return Err(DdsError::AlreadyDeleted);
        };
        Ok(())
    }

    #[tracing::instrument(skip(self))]
    pub fn lookup_data_reader(
        &mut self,
        subscriber_handle: &InstanceHandle,
        topic_name: String,
    ) -> DdsResult<Option<InstanceHandle>> {
        if !BUILT_IN_TOPIC_NAME_LIST.contains(&topic_name.as_str())
            && !self
                .domain_participant
                .locally_created_topic_list
                .iter()
                .any(|x| x.topic_name.as_ref() == topic_name.as_str())
        {
            return Err(DdsError::BadParameter);
        }

        // Built-in subscriber is identified by the handle of the participant itself
        if &self.domain_participant.instance_handle == subscriber_handle {
            let handle = match topic_name.as_str() {
                DCPS_PARTICIPANT => {
                    self.domain_participant
                        .builtin_subscriber
                        .dcps_participant_reader
                        .instance_handle
                }
                DCPS_PARTICIPANTS_SECURE => {
                    match &self
                        .domain_participant
                        .builtin_subscriber
                        .dcps_participant_secure_reader
                    {
                        Some(r) => r.instance_handle,
                        None => return Ok(None),
                    }
                }
                DCPS_TOPIC => {
                    self.domain_participant
                        .builtin_subscriber
                        .dcps_topic_reader
                        .instance_handle
                }
                DCPS_PUBLICATION => {
                    self.domain_participant
                        .builtin_subscriber
                        .dcps_publication_reader
                        .instance_handle
                }
                DCPS_PUBLICATIONS_SECURE => {
                    match &self
                        .domain_participant
                        .builtin_subscriber
                        .dcps_publications_secure_reader
                    {
                        Some(r) => r.instance_handle,
                        None => return Ok(None),
                    }
                }
                DCPS_SUBSCRIPTION => {
                    self.domain_participant
                        .builtin_subscriber
                        .dcps_subscription_reader
                        .instance_handle
                }
                DCPS_SUBSCRIPTIONS_SECURE => {
                    match &self
                        .domain_participant
                        .builtin_subscriber
                        .dcps_subscriptions_secure_reader
                    {
                        Some(r) => r.instance_handle,
                        None => return Ok(None),
                    }
                }
                DCPS_PARTICIPANT_MESSAGE => {
                    self.domain_participant
                        .builtin_subscriber
                        .participant_message_reader
                        .instance_handle
                }
                DCPS_PARTICIPANT_MESSAGE_SECURE => {
                    match &self
                        .domain_participant
                        .builtin_subscriber
                        .participant_message_secure_reader
                    {
                        Some(r) => r.instance_handle,
                        None => return Ok(None),
                    }
                }
                DCPS_PARTICIPANT_STATELESS_MESSAGE => {
                    match &self
                        .domain_participant
                        .builtin_subscriber
                        .participant_stateless_message_reader
                    {
                        Some(r) => r.instance_handle,
                        None => return Ok(None),
                    }
                }
                DCPS_PARTICIPANT_VOLATILE_MESSAGE_SECURE => {
                    match &self
                        .domain_participant
                        .builtin_subscriber
                        .participant_volatile_message_secure_reader
                    {
                        Some(r) => r.instance_handle,
                        None => return Ok(None),
                    }
                }
                TYPE_LOOKUP_REQUEST_TOPIC_NAME => {
                    self.domain_participant
                        .builtin_subscriber
                        .type_lookup_request_reader
                        .instance_handle
                }
                TYPE_LOOKUP_REPLY_TOPIC_NAME => {
                    self.domain_participant
                        .builtin_subscriber
                        .type_lookup_reply_reader
                        .instance_handle
                }
                _ => return Ok(None),
            };
            Ok(Some(handle))
        } else {
            let Some(s) = self
                .domain_participant
                .user_defined_subscriber_list
                .iter_mut()
                .find(|x| &x.subscriber_entity.instance_handle == subscriber_handle)
            else {
                return Err(DdsError::AlreadyDeleted);
            };
            Ok(s.data_reader_list
                .iter_mut()
                .find(|dr| dr.topic_name.as_ref() == topic_name.as_str())
                .map(|x| x.instance_handle))
        }
    }

    #[tracing::instrument(skip(self))]
    pub fn set_default_data_reader_qos(
        &mut self,
        subscriber_handle: &InstanceHandle,
        qos: QosKind<DataReaderQos>,
    ) -> DdsResult<()> {
        let Some(subscriber) = self
            .domain_participant
            .user_defined_subscriber_list
            .iter_mut()
            .find(|x| &x.subscriber_entity.instance_handle == subscriber_handle)
        else {
            return Err(DdsError::AlreadyDeleted);
        };
        let qos = match qos {
            QosKind::Default => DataReaderQos::default(),
            QosKind::Specific(q) => q,
        };
        qos.is_consistent()?;
        subscriber.default_data_reader_qos = qos;
        Ok(())
    }

    #[tracing::instrument(skip(self))]
    pub fn get_default_data_reader_qos(
        &mut self,
        subscriber_handle: &InstanceHandle,
    ) -> DdsResult<DataReaderQos> {
        let Some(subscriber) = self
            .domain_participant
            .user_defined_subscriber_list
            .iter_mut()
            .find(|x| &x.subscriber_entity.instance_handle == subscriber_handle)
        else {
            return Err(DdsError::AlreadyDeleted);
        };

        Ok(subscriber.default_data_reader_qos.clone())
    }

    #[tracing::instrument(skip(self))]
    pub fn set_subscriber_qos(
        &mut self,
        subscriber_handle: &InstanceHandle,
        qos: QosKind<SubscriberQos>,
    ) -> DdsResult<()> {
        let qos = match qos {
            QosKind::Default => self.domain_participant.default_subscriber_qos.clone(),
            QosKind::Specific(q) => q,
        };

        let Some(subscriber) = self
            .domain_participant
            .user_defined_subscriber_list
            .iter_mut()
            .find(|x| &x.subscriber_entity.instance_handle == subscriber_handle)
        else {
            return Err(DdsError::AlreadyDeleted);
        };

        if subscriber.subscriber_entity.enabled {
            subscriber.subscriber_entity.qos.check_immutability(&qos)?;
        }
        subscriber.subscriber_entity.qos = qos;
        Ok(())
    }

    #[tracing::instrument(skip(self))]
    pub fn get_subscriber_qos(
        &mut self,
        subscriber_handle: &InstanceHandle,
    ) -> DdsResult<SubscriberQos> {
        let Some(subscriber) = self
            .domain_participant
            .user_defined_subscriber_list
            .iter_mut()
            .find(|x| &x.subscriber_entity.instance_handle == subscriber_handle)
        else {
            return Err(DdsError::AlreadyDeleted);
        };

        Ok(subscriber.subscriber_entity.qos.clone())
    }

    #[tracing::instrument(skip(self, listener_sender_task, spawner))]
    pub fn set_subscriber_listener(
        &mut self,
        subscriber_handle: &InstanceHandle,
        listener_sender_task: Option<DcpsSubscriberListener>,
        listener_mask: StatusMask,
        spawner: &impl Spawner,
    ) -> DdsResult<()> {
        let Some(subscriber) = self
            .domain_participant
            .user_defined_subscriber_list
            .iter_mut()
            .find(|x| &x.subscriber_entity.instance_handle == subscriber_handle)
        else {
            return Err(DdsError::AlreadyDeleted);
        };

        let listener_sender = listener_sender_task.map(|l| l.spawn(spawner));
        subscriber.listener_sender = listener_sender;
        subscriber.listener_mask = listener_mask;
        Ok(())
    }

    #[tracing::instrument(skip(self))]
    pub fn begin_access(&mut self, subscriber_handle: &InstanceHandle) -> DdsResult<()> {
        let Some(subscriber) = self
            .domain_participant
            .user_defined_subscriber_list
            .iter_mut()
            .find(|x| &x.subscriber_entity.instance_handle == subscriber_handle)
        else {
            return Err(DdsError::AlreadyDeleted);
        };

        if subscriber.subscriber_entity.qos.presentation.access_scope
            == PresentationQosPolicyAccessScopeKind::Group
        {
            subscriber.access_depth += 1;
        }
        Ok(())
    }

    #[tracing::instrument(skip(self))]
    pub fn end_access(&mut self, subscriber_handle: &InstanceHandle) -> DdsResult<()> {
        let Some(subscriber) = self
            .domain_participant
            .user_defined_subscriber_list
            .iter_mut()
            .find(|x| &x.subscriber_entity.instance_handle == subscriber_handle)
        else {
            return Err(DdsError::AlreadyDeleted);
        };

        if subscriber.subscriber_entity.qos.presentation.access_scope
            == PresentationQosPolicyAccessScopeKind::Group
        {
            if subscriber.access_depth == 0 {
                return Err(DdsError::PreconditionNotMet(String::from(
                    "end_access called without matching begin_access",
                )));
            }
            subscriber.access_depth -= 1;
        }
        Ok(())
    }
}
