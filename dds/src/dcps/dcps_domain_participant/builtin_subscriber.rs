use crate::{
    builtin_topics::{
        DCPS_PARTICIPANT, DCPS_PARTICIPANT_MESSAGE, DCPS_PARTICIPANT_MESSAGE_SECURE,
        DCPS_PARTICIPANT_STATELESS_MESSAGE, DCPS_PARTICIPANT_VOLATILE_MESSAGE_SECURE,
        DCPS_PARTICIPANTS_SECURE, DCPS_PUBLICATION, DCPS_PUBLICATIONS_SECURE, DCPS_SUBSCRIPTION,
        DCPS_SUBSCRIPTIONS_SECURE, DCPS_TOPIC,
    },
    dcps::dcps_domain_participant::{
        builtin_constants::{
            ENTITYID_P2P_BUILTIN_PARTICIPANT_MESSAGE_READER, PARTICIPANT_STATELESS_READER_QOS,
            PARTICIPANT_VOLATILE_SECURE_READER_QOS,
        },
        builtin_data_reader::BuiltinDataReader,
        data_reader_entity::{DataReaderEntity, SampleList},
        subscriber_entity::SubscriberEntity,
    },
    infrastructure::{
        error::{DdsError, DdsResult},
        instance::InstanceHandle,
        qos::{DataReaderQos, SubscriberQos},
        sample_info::{InstanceStateMask, SampleStateMask, ViewStateMask},
    },
    rtps::{
        stateful_reader::RtpsStatefulReader, stateless_reader::RtpsStatelessReader,
        types::ReliabilityKind,
    },
    security::builtin_constants::{
        ENTITYID_P2P_BUILTIN_PARTICIPANT_MESSAGE_SECURE_READER,
        ENTITYID_P2P_BUILTIN_PARTICIPANT_STATELESS_READER,
        ENTITYID_P2P_BUILTIN_PARTICIPANT_VOLATILE_SECURE_READER,
        ENTITYID_SEDP_BUILTIN_PUBLICATIONS_SECURE_READER,
        ENTITYID_SEDP_BUILTIN_SUBSCRIPTIONS_SECURE_READER,
        ENTITYID_SPDP_RELIABLE_BUILTIN_PARTICIPANT_SECURE_READER,
        ENTITYID_TL_SVC_REPLY_SECURE_READER, ENTITYID_TL_SVC_REQ_SECURE_READER,
    },
    transport::types::{Guid, GuidPrefix},
};
use alloc::sync::Arc;
use core::ops::{Deref, DerefMut};

use super::builtin_constants::{
    ENTITYID_BUILTIN_SUBSCRIBER, ENTITYID_SEDP_BUILTIN_PUBLICATIONS_DETECTOR,
    ENTITYID_SEDP_BUILTIN_SUBSCRIPTIONS_DETECTOR, ENTITYID_SEDP_BUILTIN_TOPICS_DETECTOR,
    ENTITYID_SPDP_BUILTIN_PARTICIPANT_READER, ENTITYID_TL_SVC_REPLY_READER,
    ENTITYID_TL_SVC_REQ_READER, SEDP_DATA_READER_QOS, SPDP_READER_QOS, TYPE_LOOKUP_READER_QOS,
    TYPE_LOOKUP_REPLY_TOPIC_NAME, TYPE_LOOKUP_REQUEST_TOPIC_NAME,
};

pub struct BuiltinSubscriber {
    pub subscriber_entity: SubscriberEntity,
    pub dcps_participant_reader: BuiltinDataReader<RtpsStatelessReader>,
    pub dcps_participant_secure_reader: Option<BuiltinDataReader<RtpsStatefulReader>>,
    pub dcps_topic_reader: BuiltinDataReader<RtpsStatefulReader>,
    pub dcps_publication_reader: BuiltinDataReader<RtpsStatefulReader>,
    pub dcps_publications_secure_reader: Option<BuiltinDataReader<RtpsStatefulReader>>,
    pub dcps_subscription_reader: BuiltinDataReader<RtpsStatefulReader>,
    pub dcps_subscriptions_secure_reader: Option<BuiltinDataReader<RtpsStatefulReader>>,
    pub participant_message_reader: BuiltinDataReader<RtpsStatefulReader>,
    pub participant_message_secure_reader: Option<BuiltinDataReader<RtpsStatefulReader>>,
    pub participant_stateless_message_reader: Option<BuiltinDataReader<RtpsStatelessReader>>,
    pub participant_volatile_message_secure_reader: Option<BuiltinDataReader<RtpsStatefulReader>>,
    pub type_lookup_request_reader: BuiltinDataReader<RtpsStatefulReader>,
    pub type_lookup_reply_reader: BuiltinDataReader<RtpsStatefulReader>,
    pub type_lookup_request_secure_reader: Option<BuiltinDataReader<RtpsStatefulReader>>,
    pub type_lookup_reply_secure_reader: Option<BuiltinDataReader<RtpsStatefulReader>>,
}

impl Deref for BuiltinSubscriber {
    type Target = SubscriberEntity;

    fn deref(&self) -> &Self::Target {
        &self.subscriber_entity
    }
}

impl DerefMut for BuiltinSubscriber {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.subscriber_entity
    }
}

fn create_reliable_builtin_reader(
    guid_prefix: GuidPrefix,
    entity_id: crate::transport::types::EntityId,
    qos: DataReaderQos,
    topic_name: &str,
) -> BuiltinDataReader<RtpsStatefulReader> {
    let transport_reader =
        RtpsStatefulReader::new(Guid::new(guid_prefix, entity_id), ReliabilityKind::Reliable);
    BuiltinDataReader::new(
        InstanceHandle::new(transport_reader.guid().into()),
        qos,
        Arc::from(topic_name),
        transport_reader,
    )
}

impl BuiltinSubscriber {
    pub fn new(guid_prefix: GuidPrefix, has_security: bool) -> Self {
        let subscriber_entity = SubscriberEntity::new(
            InstanceHandle::new(Guid::new(guid_prefix, ENTITYID_BUILTIN_SUBSCRIBER).into()),
            SubscriberQos::default(),
        );

        let rtps_stateless_reader = RtpsStatelessReader::new(Guid::new(
            guid_prefix,
            ENTITYID_SPDP_BUILTIN_PARTICIPANT_READER,
        ));
        let dcps_participant_reader = BuiltinDataReader::new(
            InstanceHandle::new(rtps_stateless_reader.guid().into()),
            SPDP_READER_QOS,
            Arc::from(DCPS_PARTICIPANT),
            rtps_stateless_reader,
        );

        let dcps_participant_secure_reader = has_security.then(|| {
            create_reliable_builtin_reader(
                guid_prefix,
                ENTITYID_SPDP_RELIABLE_BUILTIN_PARTICIPANT_SECURE_READER,
                SEDP_DATA_READER_QOS,
                DCPS_PARTICIPANTS_SECURE,
            )
        });

        let dcps_topic_reader = create_reliable_builtin_reader(
            guid_prefix,
            ENTITYID_SEDP_BUILTIN_TOPICS_DETECTOR,
            SEDP_DATA_READER_QOS,
            DCPS_TOPIC,
        );

        let dcps_publication_reader = create_reliable_builtin_reader(
            guid_prefix,
            ENTITYID_SEDP_BUILTIN_PUBLICATIONS_DETECTOR,
            SEDP_DATA_READER_QOS,
            DCPS_PUBLICATION,
        );

        let dcps_publications_secure_reader = has_security.then(|| {
            create_reliable_builtin_reader(
                guid_prefix,
                ENTITYID_SEDP_BUILTIN_PUBLICATIONS_SECURE_READER,
                SEDP_DATA_READER_QOS,
                DCPS_PUBLICATIONS_SECURE,
            )
        });

        let dcps_subscription_reader = create_reliable_builtin_reader(
            guid_prefix,
            ENTITYID_SEDP_BUILTIN_SUBSCRIPTIONS_DETECTOR,
            SEDP_DATA_READER_QOS,
            DCPS_SUBSCRIPTION,
        );

        let dcps_subscriptions_secure_reader = has_security.then(|| {
            create_reliable_builtin_reader(
                guid_prefix,
                ENTITYID_SEDP_BUILTIN_SUBSCRIPTIONS_SECURE_READER,
                SEDP_DATA_READER_QOS,
                DCPS_SUBSCRIPTIONS_SECURE,
            )
        });

        let participant_message_reader = create_reliable_builtin_reader(
            guid_prefix,
            ENTITYID_P2P_BUILTIN_PARTICIPANT_MESSAGE_READER,
            SEDP_DATA_READER_QOS,
            DCPS_PARTICIPANT_MESSAGE,
        );

        let participant_message_secure_reader = has_security.then(|| {
            create_reliable_builtin_reader(
                guid_prefix,
                ENTITYID_P2P_BUILTIN_PARTICIPANT_MESSAGE_SECURE_READER,
                SEDP_DATA_READER_QOS,
                DCPS_PARTICIPANT_MESSAGE_SECURE,
            )
        });

        let participant_stateless_message_reader = has_security.then(|| {
            let transport_reader = RtpsStatelessReader::new(Guid::new(
                guid_prefix,
                ENTITYID_P2P_BUILTIN_PARTICIPANT_STATELESS_READER,
            ));
            BuiltinDataReader::new(
                InstanceHandle::new(transport_reader.guid().into()),
                PARTICIPANT_STATELESS_READER_QOS,
                Arc::from(DCPS_PARTICIPANT_STATELESS_MESSAGE),
                transport_reader,
            )
        });

        let participant_volatile_message_secure_reader = has_security.then(|| {
            create_reliable_builtin_reader(
                guid_prefix,
                ENTITYID_P2P_BUILTIN_PARTICIPANT_VOLATILE_SECURE_READER,
                PARTICIPANT_VOLATILE_SECURE_READER_QOS,
                DCPS_PARTICIPANT_VOLATILE_MESSAGE_SECURE,
            )
        });

        let type_lookup_request_reader = create_reliable_builtin_reader(
            guid_prefix,
            ENTITYID_TL_SVC_REQ_READER,
            TYPE_LOOKUP_READER_QOS,
            TYPE_LOOKUP_REQUEST_TOPIC_NAME,
        );

        let type_lookup_reply_reader = create_reliable_builtin_reader(
            guid_prefix,
            ENTITYID_TL_SVC_REPLY_READER,
            TYPE_LOOKUP_READER_QOS,
            TYPE_LOOKUP_REPLY_TOPIC_NAME,
        );

        let type_lookup_request_secure_reader = has_security.then(|| {
            create_reliable_builtin_reader(
                guid_prefix,
                ENTITYID_TL_SVC_REQ_SECURE_READER,
                TYPE_LOOKUP_READER_QOS,
                TYPE_LOOKUP_REQUEST_TOPIC_NAME,
            )
        });

        let type_lookup_reply_secure_reader = has_security.then(|| {
            create_reliable_builtin_reader(
                guid_prefix,
                ENTITYID_TL_SVC_REPLY_SECURE_READER,
                TYPE_LOOKUP_READER_QOS,
                TYPE_LOOKUP_REPLY_TOPIC_NAME,
            )
        });

        Self {
            subscriber_entity,
            dcps_participant_reader,
            dcps_participant_secure_reader,
            dcps_topic_reader,
            dcps_publication_reader,
            dcps_publications_secure_reader,
            dcps_subscription_reader,
            dcps_subscriptions_secure_reader,
            participant_message_reader,
            participant_message_secure_reader,
            participant_stateless_message_reader,
            participant_volatile_message_secure_reader,
            type_lookup_request_reader,
            type_lookup_reply_reader,
            type_lookup_request_secure_reader,
            type_lookup_reply_secure_reader,
        }
    }

    pub fn enable(&mut self) {
        self.dcps_participant_reader.enabled = true;
        if let Some(dr) = &mut self.participant_stateless_message_reader {
            dr.enabled = true;
        }
        for dr in self.stateful_data_reader_list_mut() {
            dr.enabled = true;
        }
        self.subscriber_entity.enabled = true;
    }

    pub fn stateless_data_reader_list(
        &self,
    ) -> impl Iterator<Item = &DataReaderEntity<RtpsStatelessReader>> {
        [
            Some(&self.dcps_participant_reader),
            self.participant_stateless_message_reader.as_ref(),
        ]
        .into_iter()
        .flatten()
    }

    pub fn stateful_data_reader_list(
        &self,
    ) -> impl Iterator<Item = &DataReaderEntity<RtpsStatefulReader>> {
        let base = [
            &self.dcps_topic_reader,
            &self.dcps_publication_reader,
            &self.dcps_subscription_reader,
            &self.participant_message_reader,
            &self.type_lookup_request_reader,
            &self.type_lookup_reply_reader,
        ];
        let secure = [
            self.dcps_participant_secure_reader.as_ref(),
            self.dcps_publications_secure_reader.as_ref(),
            self.dcps_subscriptions_secure_reader.as_ref(),
            self.participant_message_secure_reader.as_ref(),
            self.participant_volatile_message_secure_reader.as_ref(),
            self.type_lookup_request_secure_reader.as_ref(),
            self.type_lookup_reply_secure_reader.as_ref(),
        ];
        base.into_iter().chain(secure.into_iter().flatten())
    }

    pub fn stateful_data_reader_list_mut(
        &mut self,
    ) -> impl Iterator<Item = &mut DataReaderEntity<RtpsStatefulReader>> {
        let base = [
            &mut self.dcps_topic_reader,
            &mut self.dcps_publication_reader,
            &mut self.dcps_subscription_reader,
            &mut self.participant_message_reader,
            &mut self.type_lookup_request_reader,
            &mut self.type_lookup_reply_reader,
        ];
        let secure = [
            self.dcps_participant_secure_reader.as_mut(),
            self.dcps_publications_secure_reader.as_mut(),
            self.dcps_subscriptions_secure_reader.as_mut(),
            self.participant_message_secure_reader.as_mut(),
            self.participant_volatile_message_secure_reader.as_mut(),
            self.type_lookup_request_secure_reader.as_mut(),
            self.type_lookup_reply_secure_reader.as_mut(),
        ];
        base.into_iter().chain(secure.into_iter().flatten())
    }

    pub fn get_data_reader_qos(
        &self,
        data_reader_handle: &InstanceHandle,
    ) -> DdsResult<DataReaderQos> {
        if let Some(dr) = self
            .stateless_data_reader_list()
            .find(|dr| &dr.instance_handle == data_reader_handle)
        {
            Ok(dr.qos.clone())
        } else if let Some(dr) = self
            .stateful_data_reader_list()
            .find(|dr| &dr.instance_handle == data_reader_handle)
        {
            Ok(dr.qos.clone())
        } else {
            Err(DdsError::AlreadyDeleted)
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn read(
        &mut self,
        data_reader_handle: &InstanceHandle,
        max_samples: i32,
        sample_state_mask: SampleStateMask,
        view_state_mask: ViewStateMask,
        instance_state_mask: InstanceStateMask,
        specific_instance_handle: &Option<InstanceHandle>,
    ) -> DdsResult<(SampleList, Arc<str>)> {
        if let Some(dr) = [
            Some(&mut self.dcps_participant_reader),
            self.participant_stateless_message_reader.as_mut(),
        ]
        .into_iter()
        .flatten()
        .find(|dr| &dr.instance_handle == data_reader_handle)
        {
            let sample_list = dr.read(
                max_samples,
                sample_state_mask,
                view_state_mask,
                instance_state_mask,
                specific_instance_handle,
                &self.subscriber_entity.qos.presentation,
            )?;
            Ok((sample_list, dr.topic_name.clone()))
        } else if let Some(dr) = [
            Some(&mut self.dcps_topic_reader),
            Some(&mut self.dcps_publication_reader),
            Some(&mut self.dcps_subscription_reader),
            Some(&mut self.participant_message_reader),
            Some(&mut self.type_lookup_request_reader),
            Some(&mut self.type_lookup_reply_reader),
            self.dcps_participant_secure_reader.as_mut(),
            self.dcps_publications_secure_reader.as_mut(),
            self.dcps_subscriptions_secure_reader.as_mut(),
            self.participant_message_secure_reader.as_mut(),
            self.participant_volatile_message_secure_reader.as_mut(),
            self.type_lookup_request_secure_reader.as_mut(),
            self.type_lookup_reply_secure_reader.as_mut(),
        ]
        .into_iter()
        .flatten()
        .find(|dr| &dr.instance_handle == data_reader_handle)
        {
            let sample_list = dr.read(
                max_samples,
                sample_state_mask,
                view_state_mask,
                instance_state_mask,
                specific_instance_handle,
                &self.subscriber_entity.qos.presentation,
            )?;
            Ok((sample_list, dr.topic_name.clone()))
        } else {
            Err(DdsError::AlreadyDeleted)
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn take(
        &mut self,
        data_reader_handle: &InstanceHandle,
        max_samples: i32,
        sample_state_mask: SampleStateMask,
        view_state_mask: ViewStateMask,
        instance_state_mask: InstanceStateMask,
        specific_instance_handle: &Option<InstanceHandle>,
    ) -> DdsResult<(SampleList, Arc<str>)> {
        if let Some(dr) = [
            Some(&mut self.dcps_participant_reader),
            self.participant_stateless_message_reader.as_mut(),
        ]
        .into_iter()
        .flatten()
        .find(|dr| &dr.instance_handle == data_reader_handle)
        {
            let sample_list = dr.take(
                max_samples,
                sample_state_mask,
                view_state_mask,
                instance_state_mask,
                specific_instance_handle,
                &self.subscriber_entity.qos.presentation,
            )?;
            Ok((sample_list, dr.topic_name.clone()))
        } else if let Some(dr) = [
            Some(&mut self.dcps_topic_reader),
            Some(&mut self.dcps_publication_reader),
            Some(&mut self.dcps_subscription_reader),
            Some(&mut self.participant_message_reader),
            Some(&mut self.type_lookup_request_reader),
            Some(&mut self.type_lookup_reply_reader),
            self.dcps_participant_secure_reader.as_mut(),
            self.dcps_publications_secure_reader.as_mut(),
            self.dcps_subscriptions_secure_reader.as_mut(),
            self.participant_message_secure_reader.as_mut(),
            self.participant_volatile_message_secure_reader.as_mut(),
            self.type_lookup_request_secure_reader.as_mut(),
            self.type_lookup_reply_secure_reader.as_mut(),
        ]
        .into_iter()
        .flatten()
        .find(|dr| &dr.instance_handle == data_reader_handle)
        {
            let sample_list = dr.take(
                max_samples,
                sample_state_mask,
                view_state_mask,
                instance_state_mask,
                specific_instance_handle,
                &self.subscriber_entity.qos.presentation,
            )?;
            Ok((sample_list, dr.topic_name.clone()))
        } else {
            Err(DdsError::AlreadyDeleted)
        }
    }
}
