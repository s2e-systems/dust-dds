use crate::{
    dcps::{
        builtin_topics::{MessageIdentity, ParticipantGenericMessage},
        data_representation_builtin_endpoints::spdp_discovered_participant_data::{
            BuiltinEndpointSet, SpdpDiscoveredParticipantData,
        },
        dcps_domain_participant::{
            participant_entity::DcpsDomainParticipant,
            security_methods::RemoteParticipantSecurityHandles,
        },
    },
    infrastructure::{instance::InstanceHandle, time::Time},
    rtps::types::Property,
    security::{
        builtin_constants::{
            ENTITYID_P2P_BUILTIN_PARTICIPANT_MESSAGE_SECURE_READER,
            ENTITYID_P2P_BUILTIN_PARTICIPANT_MESSAGE_SECURE_WRITER,
            ENTITYID_P2P_BUILTIN_PARTICIPANT_VOLATILE_SECURE_READER,
            ENTITYID_P2P_BUILTIN_PARTICIPANT_VOLATILE_SECURE_WRITER,
            ENTITYID_SEDP_BUILTIN_PUBLICATIONS_SECURE_READER,
            ENTITYID_SEDP_BUILTIN_PUBLICATIONS_SECURE_WRITER,
            ENTITYID_SEDP_BUILTIN_SUBSCRIPTIONS_SECURE_READER,
            ENTITYID_SEDP_BUILTIN_SUBSCRIPTIONS_SECURE_WRITER,
            ENTITYID_SPDP_RELIABLE_BUILTIN_PARTICIPANT_SECURE_READER,
            ENTITYID_SPDP_RELIABLE_BUILTIN_PARTICIPANT_SECURE_WRITER,
            ENTITYID_TL_SVC_REPLY_SECURE_READER, ENTITYID_TL_SVC_REPLY_SECURE_WRITER,
            ENTITYID_TL_SVC_REQ_SECURE_READER, ENTITYID_TL_SVC_REQ_SECURE_WRITER,
            GMCLASSID_SECURITY_DATAREADER_CRYPTO_TOKENS,
            GMCLASSID_SECURITY_DATAWRITER_CRYPTO_TOKENS,
            GMCLASSID_SECURITY_PARTICIPANT_CRYPTO_TOKENS,
        },
        plugins::{
            access_control::AccessControl,
            authentication::Authentication,
            cryptographic::{
                CryptoKeyFactory, Cryptographic, RegisterLocalDatareaderOut,
                RegisterLocalDatawriterOut,
            },
            types::SecurityException,
        },
        types::{
            BuiltinEndpointSetExt, CryptoToken, CryptoTokenSeq,
            CryptoTransformKeyRevisionIntHolder, EndpointSecurityConfig, ParticipantSecurityConfig,
        },
    },
    transport::{
        interface::RtpsParticipant,
        types::{EntityId, GUID_UNKNOWN, Guid, GuidPrefix},
    },
    xtypes::{serializer::serialize_cdr2_le, type_support::TypeSupport},
};
use alloc::{string::String, vec::Vec};

/// Prefix for properties forwarded to the Cryptographic plugin (Section 9.5.1.8).
pub(crate) const CRYPTO_PROPERTY_PREFIX: &str = "dds.sec.crypto.";

/// Property name identifying the volatile secure builtin endpoint (Section 9.8.9.1).
pub(crate) const BUILTIN_ENDPOINT_NAME_PROPERTY: &str = "dds.sec.builtin_endpoint_name";
pub(crate) const BUILTIN_VOLATILE_WRITER_NAME: &str =
    "BuiltinParticipantVolatileMessageSecureWriter";
pub(crate) const BUILTIN_VOLATILE_READER_NAME: &str =
    "BuiltinParticipantVolatileMessageSecureReader";

/// Per-remote-participant cryptographic handles maintained by the local participant.
pub struct RemoteParticipantCryptoHandles<Crypto: Cryptographic> {
    pub guid_prefix: GuidPrefix,
    pub participant_crypto_handle: <Crypto as CryptoKeyFactory>::ParticipantCryptoHandle,
    /// Matched remote builtin readers for our local builtin secure writers:
    /// `(local_builtin_writer_entity_id, remote_builtin_reader_entity_id, handle)`
    pub matched_builtin_readers: Vec<(
        EntityId,
        EntityId,
        <Crypto as CryptoKeyFactory>::DatareaderCryptoHandle,
    )>,
    /// Matched remote builtin writers for our local builtin secure readers:
    /// `(local_builtin_reader_entity_id, remote_builtin_writer_entity_id, handle)`
    pub matched_builtin_writers: Vec<(
        EntityId,
        EntityId,
        <Crypto as CryptoKeyFactory>::DatawriterCryptoHandle,
    )>,
    /// Matched remote user readers for our local user writers:
    /// `(local_writer_guid, remote_reader_guid, handle)`
    pub matched_user_readers: Vec<(
        Guid,
        Guid,
        <Crypto as CryptoKeyFactory>::DatareaderCryptoHandle,
    )>,
    /// Matched remote user writers for our local user readers:
    /// `(local_reader_guid, remote_writer_guid, handle)`
    pub matched_user_writers: Vec<(
        Guid,
        Guid,
        <Crypto as CryptoKeyFactory>::DatawriterCryptoHandle,
    )>,
}

/// Cryptographic handles for the local participant, its endpoints, and matched remote entities.
pub struct CryptoHandles<Crypto: Cryptographic> {
    pub local_participant: Option<<Crypto as CryptoKeyFactory>::ParticipantCryptoHandle>,
    pub local_builtin_writers: Vec<(
        EntityId,
        <Crypto as CryptoKeyFactory>::DatawriterCryptoHandle,
    )>,
    pub local_builtin_readers: Vec<(
        EntityId,
        <Crypto as CryptoKeyFactory>::DatareaderCryptoHandle,
    )>,
    pub local_user_writers: Vec<(Guid, <Crypto as CryptoKeyFactory>::DatawriterCryptoHandle)>,
    pub local_user_readers: Vec<(Guid, <Crypto as CryptoKeyFactory>::DatareaderCryptoHandle)>,
    pub remote_participants: Vec<RemoteParticipantCryptoHandles<Crypto>>,
}

impl<Crypto: Cryptographic> Default for CryptoHandles<Crypto> {
    fn default() -> Self {
        Self {
            local_participant: None,
            local_builtin_writers: Vec::new(),
            local_builtin_readers: Vec::new(),
            local_user_writers: Vec::new(),
            local_user_readers: Vec::new(),
            remote_participants: Vec::new(),
        }
    }
}

/// Collects properties with prefix `"dds.sec.crypto."` from QoS plus AC endpoint properties.
pub(crate) fn collect_crypto_properties(
    qos_properties: &[Property],
    ac_properties: &[Property],
) -> Vec<Property> {
    let mut props: Vec<Property> = qos_properties
        .iter()
        .filter(|p| p.name.starts_with(CRYPTO_PROPERTY_PREFIX))
        .cloned()
        .collect();
    props.extend(ac_properties.iter().cloned());
    props
}

/// Registers local builtin secure endpoints with the Cryptographic plugin
/// according to Sections 9.8.9.1 and 9.8.9.3.
pub(crate) fn register_local_builtin_secure_endpoints<Crypto: Cryptographic>(
    crypto_plugin: &mut Crypto,
    crypto_handles: &mut CryptoHandles<Crypto>,
    guid_prefix: GuidPrefix,
    participant_security_config: &ParticipantSecurityConfig,
) -> Result<(), SecurityException> {
    let Some(local_participant_crypto) = crypto_handles.local_participant.as_ref() else {
        return Ok(());
    };

    let submessage_protected_config = EndpointSecurityConfig {
        is_submessage_protected: true,
        ..Default::default()
    };

    // Section 9.8.9.1: Volatile secure endpoints always registered with dds.sec.builtin_endpoint_name.
    let volatile_writer_props = [Property {
        name: String::from(BUILTIN_ENDPOINT_NAME_PROPERTY),
        value: String::from(BUILTIN_VOLATILE_WRITER_NAME),
        propagate: false,
    }];
    let RegisterLocalDatawriterOut {
        datawriter_crypto_handle: volatile_writer_handle,
        ..
    } = crypto_plugin.register_local_datawriter(
        local_participant_crypto,
        &volatile_writer_props,
        &submessage_protected_config,
        Guid::new(
            guid_prefix,
            ENTITYID_P2P_BUILTIN_PARTICIPANT_VOLATILE_SECURE_WRITER,
        ),
    )?;
    crypto_handles.local_builtin_writers.push((
        ENTITYID_P2P_BUILTIN_PARTICIPANT_VOLATILE_SECURE_WRITER,
        volatile_writer_handle,
    ));

    let volatile_reader_props = [Property {
        name: String::from(BUILTIN_ENDPOINT_NAME_PROPERTY),
        value: String::from(BUILTIN_VOLATILE_READER_NAME),
        propagate: false,
    }];
    let RegisterLocalDatareaderOut {
        datareader_crypto_handle: volatile_reader_handle,
        ..
    } = crypto_plugin.register_local_datareader(
        local_participant_crypto,
        &volatile_reader_props,
        &submessage_protected_config,
        Guid::new(
            guid_prefix,
            ENTITYID_P2P_BUILTIN_PARTICIPANT_VOLATILE_SECURE_READER,
        ),
    )?;
    crypto_handles.local_builtin_readers.push((
        ENTITYID_P2P_BUILTIN_PARTICIPANT_VOLATILE_SECURE_READER,
        volatile_reader_handle,
    ));

    // Section 9.8.9.3: Discovery secure endpoints when is_discovery_protected == true.
    if participant_security_config.is_discovery_protected {
        let discovery_writers = [
            ENTITYID_SPDP_RELIABLE_BUILTIN_PARTICIPANT_SECURE_WRITER,
            ENTITYID_SEDP_BUILTIN_PUBLICATIONS_SECURE_WRITER,
            ENTITYID_SEDP_BUILTIN_SUBSCRIPTIONS_SECURE_WRITER,
            ENTITYID_TL_SVC_REQ_SECURE_WRITER,
            ENTITYID_TL_SVC_REPLY_SECURE_WRITER,
        ];
        for entity_id in discovery_writers {
            let RegisterLocalDatawriterOut {
                datawriter_crypto_handle,
                ..
            } = crypto_plugin.register_local_datawriter(
                local_participant_crypto,
                &[],
                &submessage_protected_config,
                Guid::new(guid_prefix, entity_id),
            )?;
            crypto_handles
                .local_builtin_writers
                .push((entity_id, datawriter_crypto_handle));
        }

        let discovery_readers = [
            ENTITYID_SPDP_RELIABLE_BUILTIN_PARTICIPANT_SECURE_READER,
            ENTITYID_SEDP_BUILTIN_PUBLICATIONS_SECURE_READER,
            ENTITYID_SEDP_BUILTIN_SUBSCRIPTIONS_SECURE_READER,
            ENTITYID_TL_SVC_REQ_SECURE_READER,
            ENTITYID_TL_SVC_REPLY_SECURE_READER,
        ];
        for entity_id in discovery_readers {
            let RegisterLocalDatareaderOut {
                datareader_crypto_handle,
                ..
            } = crypto_plugin.register_local_datareader(
                local_participant_crypto,
                &[],
                &submessage_protected_config,
                Guid::new(guid_prefix, entity_id),
            )?;
            crypto_handles
                .local_builtin_readers
                .push((entity_id, datareader_crypto_handle));
        }
    }

    // Section 9.8.9.3: Liveliness secure endpoints when is_liveliness_protected == true.
    if participant_security_config.is_liveliness_protected {
        let RegisterLocalDatawriterOut {
            datawriter_crypto_handle,
            ..
        } = crypto_plugin.register_local_datawriter(
            local_participant_crypto,
            &[],
            &submessage_protected_config,
            Guid::new(
                guid_prefix,
                ENTITYID_P2P_BUILTIN_PARTICIPANT_MESSAGE_SECURE_WRITER,
            ),
        )?;
        crypto_handles.local_builtin_writers.push((
            ENTITYID_P2P_BUILTIN_PARTICIPANT_MESSAGE_SECURE_WRITER,
            datawriter_crypto_handle,
        ));

        let RegisterLocalDatareaderOut {
            datareader_crypto_handle,
            ..
        } = crypto_plugin.register_local_datareader(
            local_participant_crypto,
            &[],
            &submessage_protected_config,
            Guid::new(
                guid_prefix,
                ENTITYID_P2P_BUILTIN_PARTICIPANT_MESSAGE_SECURE_READER,
            ),
        )?;
        crypto_handles.local_builtin_readers.push((
            ENTITYID_P2P_BUILTIN_PARTICIPANT_MESSAGE_SECURE_READER,
            datareader_crypto_handle,
        ));
    }

    Ok(())
}

/// Unregisters all remote and local cryptographic handles on participant shutdown.
pub(crate) fn unregister_all_crypto_handles<Crypto: Cryptographic>(
    crypto_plugin: &mut Crypto,
    crypto_handles: &mut CryptoHandles<Crypto>,
) {
    for remote in crypto_handles.remote_participants.drain(..) {
        for (_, _, handle) in remote.matched_user_readers {
            let _ = crypto_plugin.unregister_datareader(handle);
        }
        for (_, _, handle) in remote.matched_user_writers {
            let _ = crypto_plugin.unregister_datawriter(handle);
        }
        for (_, _, handle) in remote.matched_builtin_readers {
            let _ = crypto_plugin.unregister_datareader(handle);
        }
        for (_, _, handle) in remote.matched_builtin_writers {
            let _ = crypto_plugin.unregister_datawriter(handle);
        }
        let _ = crypto_plugin.unregister_participant(remote.participant_crypto_handle);
    }

    for (_, handle) in crypto_handles.local_user_writers.drain(..) {
        let _ = crypto_plugin.unregister_datawriter(handle);
    }
    for (_, handle) in crypto_handles.local_user_readers.drain(..) {
        let _ = crypto_plugin.unregister_datareader(handle);
    }
    for (_, handle) in crypto_handles.local_builtin_writers.drain(..) {
        let _ = crypto_plugin.unregister_datawriter(handle);
    }
    for (_, handle) in crypto_handles.local_builtin_readers.drain(..) {
        let _ = crypto_plugin.unregister_datareader(handle);
    }
    if let Some(local_participant) = crypto_handles.local_participant.take() {
        let _ = crypto_plugin.unregister_participant(local_participant);
    }
}

impl DcpsDomainParticipant {
    /// Sends crypto tokens via `BuiltinParticipantVolatileMessageSecureWriter` (Section 7.5.4 & 9.8.10).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn send_volatile_crypto_tokens<Crypto: Cryptographic>(
        &mut self,
        crypto_plugin: &mut Crypto,
        crypto_handles: &CryptoHandles<Crypto>,
        destination_participant_guid: Guid,
        destination_endpoint_guid: Guid,
        source_endpoint_guid: Guid,
        message_class_id: &str,
        tokens: CryptoTokenSeq,
        now: Time,
        transport_participant: &mut impl RtpsParticipant,
    ) {
        let local_prefix = Guid::from(*self.domain_participant.instance_handle.as_ref()).prefix();
        let source_guid = Guid::new(
            local_prefix,
            ENTITYID_P2P_BUILTIN_PARTICIPANT_VOLATILE_SECURE_WRITER,
        );
        let seq = {
            let Some(sec) = self.security_info.as_mut() else {
                let _ = crypto_plugin.return_crypto_tokens(tokens);
                return;
            };
            let s = sec.next_volatile_message_seq;
            sec.next_volatile_message_seq += 1;
            s
        };

        let msg = ParticipantGenericMessage::new(
            MessageIdentity::new(source_guid, seq),
            MessageIdentity::default(),
            destination_participant_guid,
            destination_endpoint_guid,
            source_endpoint_guid,
            message_class_id.into(),
            tokens.iter().map(|t| t.0.clone()).collect(),
        );

        let participant_config = self
            .security_info
            .as_ref()
            .map(|s| &s.participant_security_config);
        if let Ok(serialized_data) = serialize_cdr2_le(&msg.create_dynamic_sample()) {
            if let Some(w) = &mut self
                .domain_participant
                .builtin_publisher
                .participant_volatile_message_secure_writer
            {
                w.write_w_timestamp(
                    InstanceHandle::default(),
                    serialized_data,
                    now,
                    now,
                    None,
                    None,
                )
                .ok();
                super::communication_methods::write_stateful_writer_messages_secure(
                    w,
                    false,
                    true,
                    now,
                    transport_participant,
                    Some(crypto_plugin),
                    crypto_handles,
                    participant_config,
                );
            }
        }

        let _ = crypto_plugin.return_crypto_tokens(tokens);
    }

    /// Registers a newly authenticated & authorized remote participant with the Cryptographic plugin,
    /// registers its matched builtin secure endpoints, and performs initial key exchange
    /// (Sections 9.8.9.1, 9.8.9.2, 9.8.9.3, 9.8.10.1, 9.8.10.2, 9.8.10.3).
    ///
    /// Returns `false` if `register_matched_remote_participant` failed.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn register_matched_remote_participant_crypto<
        Auth: Authentication,
        Access: AccessControl,
        Crypto: Cryptographic,
    >(
        &mut self,
        remote_guid: Guid,
        spdp_data: &SpdpDiscoveredParticipantData,
        now: Time,
        transport_participant: &mut impl RtpsParticipant,
        remote_handles: &[RemoteParticipantSecurityHandles<Auth, Access>],
        crypto_plugin: &mut Crypto,
        crypto_handles: &mut CryptoHandles<Crypto>,
    ) -> bool {
        let Some(local_participant_crypto) = crypto_handles.local_participant.as_ref() else {
            return true;
        };

        if crypto_handles
            .remote_participants
            .iter()
            .any(|r| r.guid_prefix == remote_guid.prefix())
        {
            return true;
        }

        let Some(remote_sec) = remote_handles
            .iter()
            .find(|r| r.guid_prefix == remote_guid.prefix())
        else {
            return true;
        };

        let (Some(remote_identity), Some(remote_permissions), Some(shared_secret)) = (
            remote_sec.remote_identity_handle.as_ref(),
            remote_sec.remote_permissions_handle.as_ref(),
            remote_sec.shared_secret_handle.as_ref(),
        ) else {
            return true;
        };

        let Ok(remote_participant_crypto) = crypto_plugin
            .register_matched_remote_participant::<Auth, Access>(
                local_participant_crypto,
                remote_identity,
                remote_permissions,
                shared_secret,
            )
        else {
            return false;
        };

        let is_rtps_axk_protected = self
            .security_info
            .as_ref()
            .is_some_and(|s| s.participant_security_config.is_rtps_axk_protected);

        // Section 9.8.10.1: Exchange participant crypto tokens when is_rtps_axk_protected == true.
        let participant_tokens_to_send = if is_rtps_axk_protected {
            crypto_plugin
                .create_local_participant_crypto_tokens(
                    local_participant_crypto,
                    &remote_participant_crypto,
                    0,
                )
                .ok()
        } else {
            None
        };

        let endpoints = &spdp_data.participant_proxy.available_builtin_endpoints;
        let endpoints_ext = spdp_data
            .dds_participant_data
            .available_builtin_endpoints_ext
            .as_ref();

        let builtin_writer_pairs: [(EntityId, EntityId, bool, bool); 7] = [
            (
                ENTITYID_P2P_BUILTIN_PARTICIPANT_VOLATILE_SECURE_WRITER,
                ENTITYID_P2P_BUILTIN_PARTICIPANT_VOLATILE_SECURE_READER,
                endpoints
                    .has(BuiltinEndpointSet::BUILTIN_PARTICIPANT_VOLATILE_MESSAGE_SECURE_READER),
                true, // is_volatile: NEVER exchange tokens (Section 9.8.9.1)
            ),
            (
                ENTITYID_SPDP_RELIABLE_BUILTIN_PARTICIPANT_SECURE_WRITER,
                ENTITYID_SPDP_RELIABLE_BUILTIN_PARTICIPANT_SECURE_READER,
                endpoints.has(BuiltinEndpointSet::SPDP_BUILTIN_PARTICIPANT_SECURE_READER),
                false,
            ),
            (
                ENTITYID_SEDP_BUILTIN_PUBLICATIONS_SECURE_WRITER,
                ENTITYID_SEDP_BUILTIN_PUBLICATIONS_SECURE_READER,
                endpoints.has(BuiltinEndpointSet::SEDP_BUILTIN_PUBLICATIONS_SECURE_READER),
                false,
            ),
            (
                ENTITYID_SEDP_BUILTIN_SUBSCRIPTIONS_SECURE_WRITER,
                ENTITYID_SEDP_BUILTIN_SUBSCRIPTIONS_SECURE_READER,
                endpoints.has(BuiltinEndpointSet::SEDP_BUILTIN_SUBSCRIPTIONS_SECURE_READER),
                false,
            ),
            (
                ENTITYID_P2P_BUILTIN_PARTICIPANT_MESSAGE_SECURE_WRITER,
                ENTITYID_P2P_BUILTIN_PARTICIPANT_MESSAGE_SECURE_READER,
                endpoints.has(BuiltinEndpointSet::BUILTIN_PARTICIPANT_MESSAGE_SECURE_READER),
                false,
            ),
            (
                ENTITYID_TL_SVC_REQ_SECURE_WRITER,
                ENTITYID_TL_SVC_REQ_SECURE_READER,
                endpoints_ext.is_some_and(|e| {
                    e.has(BuiltinEndpointSetExt::TYPE_LOOKUP_SERVICE_REQUEST_SECURE_READER)
                }),
                false,
            ),
            (
                ENTITYID_TL_SVC_REPLY_SECURE_WRITER,
                ENTITYID_TL_SVC_REPLY_SECURE_READER,
                endpoints_ext.is_some_and(|e| {
                    e.has(BuiltinEndpointSetExt::TYPE_LOOKUP_SERVICE_REPLY_SECURE_READER)
                }),
                false,
            ),
        ];

        let builtin_reader_pairs: [(EntityId, EntityId, bool, bool); 7] = [
            (
                ENTITYID_P2P_BUILTIN_PARTICIPANT_VOLATILE_SECURE_READER,
                ENTITYID_P2P_BUILTIN_PARTICIPANT_VOLATILE_SECURE_WRITER,
                endpoints
                    .has(BuiltinEndpointSet::BUILTIN_PARTICIPANT_VOLATILE_MESSAGE_SECURE_WRITER),
                true, // is_volatile: NEVER exchange tokens (Section 9.8.9.1)
            ),
            (
                ENTITYID_SPDP_RELIABLE_BUILTIN_PARTICIPANT_SECURE_READER,
                ENTITYID_SPDP_RELIABLE_BUILTIN_PARTICIPANT_SECURE_WRITER,
                endpoints.has(BuiltinEndpointSet::SPDP_BUILTIN_PARTICIPANT_SECURE_WRITER),
                false,
            ),
            (
                ENTITYID_SEDP_BUILTIN_PUBLICATIONS_SECURE_READER,
                ENTITYID_SEDP_BUILTIN_PUBLICATIONS_SECURE_WRITER,
                endpoints.has(BuiltinEndpointSet::SEDP_BUILTIN_PUBLICATIONS_SECURE_WRITER),
                false,
            ),
            (
                ENTITYID_SEDP_BUILTIN_SUBSCRIPTIONS_SECURE_READER,
                ENTITYID_SEDP_BUILTIN_SUBSCRIPTIONS_SECURE_WRITER,
                endpoints.has(BuiltinEndpointSet::SEDP_BUILTIN_SUBSCRIPTIONS_SECURE_WRITER),
                false,
            ),
            (
                ENTITYID_P2P_BUILTIN_PARTICIPANT_MESSAGE_SECURE_READER,
                ENTITYID_P2P_BUILTIN_PARTICIPANT_MESSAGE_SECURE_WRITER,
                endpoints.has(BuiltinEndpointSet::BUILTIN_PARTICIPANT_MESSAGE_SECURE_WRITER),
                false,
            ),
            (
                ENTITYID_TL_SVC_REQ_SECURE_READER,
                ENTITYID_TL_SVC_REQ_SECURE_WRITER,
                endpoints_ext.is_some_and(|e| {
                    e.has(BuiltinEndpointSetExt::TYPE_LOOKUP_SERVICE_REQUEST_SECURE_WRITER)
                }),
                false,
            ),
            (
                ENTITYID_TL_SVC_REPLY_SECURE_READER,
                ENTITYID_TL_SVC_REPLY_SECURE_WRITER,
                endpoints_ext.is_some_and(|e| {
                    e.has(BuiltinEndpointSetExt::TYPE_LOOKUP_SERVICE_REPLY_SECURE_WRITER)
                }),
                false,
            ),
        ];

        let local_prefix = Guid::from(*self.domain_participant.instance_handle.as_ref()).prefix();
        let mut matched_builtin_readers = Vec::new();
        let mut matched_builtin_writers = Vec::new();
        let mut outgoing_writer_tokens: Vec<(Guid, Guid, CryptoTokenSeq)> = Vec::new();
        let mut outgoing_reader_tokens: Vec<(Guid, Guid, CryptoTokenSeq)> = Vec::new();

        for (local_writer_eid, remote_reader_eid, remote_has_peer, is_volatile) in
            builtin_writer_pairs
        {
            if !remote_has_peer {
                continue;
            }
            let Some((_, local_writer_crypto)) = crypto_handles
                .local_builtin_writers
                .iter()
                .find(|(eid, _)| *eid == local_writer_eid)
            else {
                continue;
            };
            if let Ok(remote_reader_crypto) = crypto_plugin
                .register_matched_remote_datareader::<Auth>(
                    local_writer_crypto,
                    &remote_participant_crypto,
                    shared_secret,
                    false,
                )
            {
                if !is_volatile {
                    if let Ok(tokens) = crypto_plugin.create_local_datawriter_crypto_tokens(
                        local_writer_crypto,
                        &remote_reader_crypto,
                        0,
                    ) {
                        outgoing_writer_tokens.push((
                            Guid::new(local_prefix, local_writer_eid),
                            Guid::new(remote_guid.prefix(), remote_reader_eid),
                            tokens,
                        ));
                    }
                }
                matched_builtin_readers.push((
                    local_writer_eid,
                    remote_reader_eid,
                    remote_reader_crypto,
                ));
            }
        }

        for (local_reader_eid, remote_writer_eid, remote_has_peer, is_volatile) in
            builtin_reader_pairs
        {
            if !remote_has_peer {
                continue;
            }
            let Some((_, local_reader_crypto)) = crypto_handles
                .local_builtin_readers
                .iter()
                .find(|(eid, _)| *eid == local_reader_eid)
            else {
                continue;
            };
            if let Ok(remote_writer_crypto) = crypto_plugin
                .register_matched_remote_datawriter::<Auth>(
                    local_reader_crypto,
                    &remote_participant_crypto,
                    shared_secret,
                )
            {
                if !is_volatile {
                    if let Ok(tokens) = crypto_plugin.create_local_datareader_crypto_tokens(
                        local_reader_crypto,
                        &remote_writer_crypto,
                        0,
                    ) {
                        outgoing_reader_tokens.push((
                            Guid::new(local_prefix, local_reader_eid),
                            Guid::new(remote_guid.prefix(), remote_writer_eid),
                            tokens,
                        ));
                    }
                }
                matched_builtin_writers.push((
                    local_reader_eid,
                    remote_writer_eid,
                    remote_writer_crypto,
                ));
            }
        }

        crypto_handles
            .remote_participants
            .push(RemoteParticipantCryptoHandles {
                guid_prefix: remote_guid.prefix(),
                participant_crypto_handle: remote_participant_crypto,
                matched_builtin_readers,
                matched_builtin_writers,
                matched_user_readers: Vec::new(),
                matched_user_writers: Vec::new(),
            });

        if let Some(tokens) = participant_tokens_to_send {
            self.send_volatile_crypto_tokens(
                crypto_plugin,
                crypto_handles,
                remote_guid,
                GUID_UNKNOWN,
                GUID_UNKNOWN,
                GMCLASSID_SECURITY_PARTICIPANT_CRYPTO_TOKENS,
                tokens,
                now,
                transport_participant,
            );
        }

        for (source_endpoint_guid, destination_endpoint_guid, tokens) in outgoing_writer_tokens {
            self.send_volatile_crypto_tokens(
                crypto_plugin,
                crypto_handles,
                remote_guid,
                destination_endpoint_guid,
                source_endpoint_guid,
                GMCLASSID_SECURITY_DATAWRITER_CRYPTO_TOKENS,
                tokens,
                now,
                transport_participant,
            );
        }

        for (source_endpoint_guid, destination_endpoint_guid, tokens) in outgoing_reader_tokens {
            self.send_volatile_crypto_tokens(
                crypto_plugin,
                crypto_handles,
                remote_guid,
                destination_endpoint_guid,
                source_endpoint_guid,
                GMCLASSID_SECURITY_DATAREADER_CRYPTO_TOKENS,
                tokens,
                now,
                transport_participant,
            );
        }

        self.drain_pending_volatile_crypto_messages(crypto_plugin, crypto_handles);
        true
    }

    /// Registers a matched remote application DataReader with a local protected DataWriter
    /// and performs Section 9.8.10.2 key exchange.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn register_matched_user_datareader_crypto<
        Auth: Authentication,
        Access: AccessControl,
        Crypto: Cryptographic,
    >(
        &mut self,
        local_writer_guid: Guid,
        remote_reader_guid: Guid,
        relay_only: bool,
        now: Time,
        transport_participant: &mut impl RtpsParticipant,
        remote_handles: &[RemoteParticipantSecurityHandles<Auth, Access>],
        crypto_plugin: &mut Crypto,
        crypto_handles: &mut CryptoHandles<Crypto>,
    ) {
        let Some((_, local_writer_crypto)) = crypto_handles
            .local_user_writers
            .iter()
            .find(|(g, _)| *g == local_writer_guid)
        else {
            return;
        };
        let Some(remote_crypto) = crypto_handles
            .remote_participants
            .iter_mut()
            .find(|r| r.guid_prefix == remote_reader_guid.prefix())
        else {
            return;
        };
        if remote_crypto
            .matched_user_readers
            .iter()
            .any(|(lw, rr, _)| *lw == local_writer_guid && *rr == remote_reader_guid)
        {
            return;
        }
        let Some(shared_secret) = remote_handles
            .iter()
            .find(|r| r.guid_prefix == remote_reader_guid.prefix())
            .and_then(|r| r.shared_secret_handle.as_ref())
        else {
            return;
        };

        let Ok(remote_reader_crypto) = crypto_plugin.register_matched_remote_datareader::<Auth>(
            local_writer_crypto,
            &remote_crypto.participant_crypto_handle,
            shared_secret,
            relay_only,
        ) else {
            return;
        };

        // Section 9.8.10.2: DataWriter registered implies is_submessage_protected || is_payload_protected.
        let tokens_to_send = crypto_plugin
            .create_local_datawriter_crypto_tokens(local_writer_crypto, &remote_reader_crypto, 0)
            .ok();

        remote_crypto.matched_user_readers.push((
            local_writer_guid,
            remote_reader_guid,
            remote_reader_crypto,
        ));

        if let Some(tokens) = tokens_to_send {
            let remote_participant_guid = Guid::new(
                remote_reader_guid.prefix(),
                crate::transport::types::ENTITYID_PARTICIPANT,
            );
            self.send_volatile_crypto_tokens(
                crypto_plugin,
                crypto_handles,
                remote_participant_guid,
                remote_reader_guid,
                local_writer_guid,
                GMCLASSID_SECURITY_DATAWRITER_CRYPTO_TOKENS,
                tokens,
                now,
                transport_participant,
            );
        }

        self.drain_pending_volatile_crypto_messages(crypto_plugin, crypto_handles);
    }

    /// Registers a matched remote application DataWriter with a local protected DataReader
    /// and performs Section 9.8.10.3 key exchange when `is_submessage_protected == true`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn register_matched_user_datawriter_crypto<
        Auth: Authentication,
        Access: AccessControl,
        Crypto: Cryptographic,
    >(
        &mut self,
        local_reader_guid: Guid,
        remote_writer_guid: Guid,
        is_submessage_protected: bool,
        now: Time,
        transport_participant: &mut impl RtpsParticipant,
        remote_handles: &[RemoteParticipantSecurityHandles<Auth, Access>],
        crypto_plugin: &mut Crypto,
        crypto_handles: &mut CryptoHandles<Crypto>,
    ) {
        let Some((_, local_reader_crypto)) = crypto_handles
            .local_user_readers
            .iter()
            .find(|(g, _)| *g == local_reader_guid)
        else {
            return;
        };
        let Some(remote_crypto) = crypto_handles
            .remote_participants
            .iter_mut()
            .find(|r| r.guid_prefix == remote_writer_guid.prefix())
        else {
            return;
        };
        if remote_crypto
            .matched_user_writers
            .iter()
            .any(|(lr, rw, _)| *lr == local_reader_guid && *rw == remote_writer_guid)
        {
            return;
        }
        let Some(shared_secret) = remote_handles
            .iter()
            .find(|r| r.guid_prefix == remote_writer_guid.prefix())
            .and_then(|r| r.shared_secret_handle.as_ref())
        else {
            return;
        };

        let Ok(remote_writer_crypto) = crypto_plugin.register_matched_remote_datawriter::<Auth>(
            local_reader_crypto,
            &remote_crypto.participant_crypto_handle,
            shared_secret,
        ) else {
            return;
        };

        // Section 9.8.10.3: DataReader key exchange ONLY when is_submessage_protected == true.
        let tokens_to_send = if is_submessage_protected {
            crypto_plugin
                .create_local_datareader_crypto_tokens(
                    local_reader_crypto,
                    &remote_writer_crypto,
                    0,
                )
                .ok()
        } else {
            None
        };

        remote_crypto.matched_user_writers.push((
            local_reader_guid,
            remote_writer_guid,
            remote_writer_crypto,
        ));

        if let Some(tokens) = tokens_to_send {
            let remote_participant_guid = Guid::new(
                remote_writer_guid.prefix(),
                crate::transport::types::ENTITYID_PARTICIPANT,
            );
            self.send_volatile_crypto_tokens(
                crypto_plugin,
                crypto_handles,
                remote_participant_guid,
                remote_writer_guid,
                local_reader_guid,
                GMCLASSID_SECURITY_DATAREADER_CRYPTO_TOKENS,
                tokens,
                now,
                transport_participant,
            );
        }

        self.drain_pending_volatile_crypto_messages(crypto_plugin, crypto_handles);
    }

    /// Unregisters all crypto handles associated with a removed remote participant.
    pub(crate) fn unregister_remote_participant_crypto<Crypto: Cryptographic>(
        &mut self,
        prefix: GuidPrefix,
        crypto_plugin: &mut Crypto,
        crypto_handles: &mut CryptoHandles<Crypto>,
    ) {
        if let Some(sec) = self.security_info.as_mut() {
            sec.pending_volatile_crypto_messages
                .retain(|m| m.message_identity.source_guid.prefix() != prefix);
        }
        if let Some(pos) = crypto_handles
            .remote_participants
            .iter()
            .position(|r| r.guid_prefix == prefix)
        {
            let remote = crypto_handles.remote_participants.remove(pos);
            for (_, _, handle) in remote.matched_user_readers {
                let _ = crypto_plugin.unregister_datareader(handle);
            }
            for (_, _, handle) in remote.matched_user_writers {
                let _ = crypto_plugin.unregister_datawriter(handle);
            }
            for (_, _, handle) in remote.matched_builtin_readers {
                let _ = crypto_plugin.unregister_datareader(handle);
            }
            for (_, _, handle) in remote.matched_builtin_writers {
                let _ = crypto_plugin.unregister_datawriter(handle);
            }
            let _ = crypto_plugin.unregister_participant(remote.participant_crypto_handle);
        }
    }

    /// Unregisters a local user DataWriter and all of its matched remote DataReader handles.
    pub(crate) fn unregister_local_user_writer_crypto<Crypto: Cryptographic>(
        local_writer_guid: Guid,
        crypto_plugin: &mut Crypto,
        crypto_handles: &mut CryptoHandles<Crypto>,
    ) {
        for remote in &mut crypto_handles.remote_participants {
            let mut i = 0;
            while i < remote.matched_user_readers.len() {
                if remote.matched_user_readers[i].0 == local_writer_guid {
                    let (_, _, handle) = remote.matched_user_readers.remove(i);
                    let _ = crypto_plugin.unregister_datareader(handle);
                } else {
                    i += 1;
                }
            }
        }
        if let Some(pos) = crypto_handles
            .local_user_writers
            .iter()
            .position(|(g, _)| *g == local_writer_guid)
        {
            let (_, handle) = crypto_handles.local_user_writers.remove(pos);
            let _ = crypto_plugin.unregister_datawriter(handle);
        }
    }

    /// Unregisters a local user DataReader and all of its matched remote DataWriter handles.
    pub(crate) fn unregister_local_user_reader_crypto<Crypto: Cryptographic>(
        local_reader_guid: Guid,
        crypto_plugin: &mut Crypto,
        crypto_handles: &mut CryptoHandles<Crypto>,
    ) {
        for remote in &mut crypto_handles.remote_participants {
            let mut i = 0;
            while i < remote.matched_user_writers.len() {
                if remote.matched_user_writers[i].0 == local_reader_guid {
                    let (_, _, handle) = remote.matched_user_writers.remove(i);
                    let _ = crypto_plugin.unregister_datawriter(handle);
                } else {
                    i += 1;
                }
            }
        }
        if let Some(pos) = crypto_handles
            .local_user_readers
            .iter()
            .position(|(g, _)| *g == local_reader_guid)
        {
            let (_, handle) = crypto_handles.local_user_readers.remove(pos);
            let _ = crypto_plugin.unregister_datareader(handle);
        }
    }

    /// Unregisters a matched remote DataReader handle (e.g. on remote subscription removal or QoS unmatch).
    pub(crate) fn unregister_matched_user_datareader_crypto<Crypto: Cryptographic>(
        local_writer_guid: Option<Guid>,
        remote_reader_guid: Guid,
        crypto_plugin: &mut Crypto,
        crypto_handles: &mut CryptoHandles<Crypto>,
    ) {
        if let Some(remote) = crypto_handles
            .remote_participants
            .iter_mut()
            .find(|r| r.guid_prefix == remote_reader_guid.prefix())
        {
            let mut i = 0;
            while i < remote.matched_user_readers.len() {
                let matches = remote.matched_user_readers[i].1 == remote_reader_guid
                    && local_writer_guid.is_none_or(|lw| remote.matched_user_readers[i].0 == lw);
                if matches {
                    let (_, _, handle) = remote.matched_user_readers.remove(i);
                    let _ = crypto_plugin.unregister_datareader(handle);
                } else {
                    i += 1;
                }
            }
        }
    }

    /// Unregisters a matched remote DataWriter handle (e.g. on remote publication removal or QoS unmatch).
    pub(crate) fn unregister_matched_user_datawriter_crypto<Crypto: Cryptographic>(
        local_reader_guid: Option<Guid>,
        remote_writer_guid: Guid,
        crypto_plugin: &mut Crypto,
        crypto_handles: &mut CryptoHandles<Crypto>,
    ) {
        if let Some(remote) = crypto_handles
            .remote_participants
            .iter_mut()
            .find(|r| r.guid_prefix == remote_writer_guid.prefix())
        {
            let mut i = 0;
            while i < remote.matched_user_writers.len() {
                let matches = remote.matched_user_writers[i].1 == remote_writer_guid
                    && local_reader_guid.is_none_or(|lr| remote.matched_user_writers[i].0 == lr);
                if matches {
                    let (_, _, handle) = remote.matched_user_writers.remove(i);
                    let _ = crypto_plugin.unregister_datawriter(handle);
                } else {
                    i += 1;
                }
            }
        }
    }

    /// Handles an incoming `ParticipantVolatileMessageSecure` (`ParticipantGenericMessage`)
    /// received on `BuiltinParticipantVolatileMessageSecureReader` (Sections 7.5.4.3 & 9.8.10).
    pub(crate) fn handle_volatile_security_message<Crypto: Cryptographic>(
        &mut self,
        msg: ParticipantGenericMessage,
        crypto_plugin: &mut Crypto,
        crypto_handles: &CryptoHandles<Crypto>,
    ) {
        let local_guid = Guid::from(*self.domain_participant.instance_handle.as_ref());
        // Section 7.5.4.3 implied filter.
        if msg.destination_participant_guid != GUID_UNKNOWN
            && msg.destination_participant_guid != local_guid
        {
            return;
        }

        if !self.try_apply_volatile_crypto_message(&msg, crypto_plugin, crypto_handles) {
            if let Some(sec) = self.security_info.as_mut() {
                sec.pending_volatile_crypto_messages.push(msg);
            }
        }
    }

    /// Replays any buffered `ParticipantVolatileMessageSecure` messages whose handles are now ready.
    pub(crate) fn drain_pending_volatile_crypto_messages<Crypto: Cryptographic>(
        &mut self,
        crypto_plugin: &mut Crypto,
        crypto_handles: &CryptoHandles<Crypto>,
    ) {
        let pending = match self.security_info.as_mut() {
            Some(sec) if !sec.pending_volatile_crypto_messages.is_empty() => {
                core::mem::take(&mut sec.pending_volatile_crypto_messages)
            }
            _ => return,
        };
        let mut still_pending = Vec::new();
        for msg in pending {
            if !self.try_apply_volatile_crypto_message(&msg, crypto_plugin, crypto_handles) {
                still_pending.push(msg);
            }
        }
        if let Some(sec) = self.security_info.as_mut() {
            sec.pending_volatile_crypto_messages.extend(still_pending);
        }
    }

    /// Attempts to apply a received crypto token message. Returns `true` if handled
    /// (or unrecognized/discarded), `false` if required crypto handles are not yet registered.
    fn try_apply_volatile_crypto_message<Crypto: Cryptographic>(
        &self,
        msg: &ParticipantGenericMessage,
        crypto_plugin: &mut Crypto,
        crypto_handles: &CryptoHandles<Crypto>,
    ) -> bool {
        let Some(local_participant_crypto) = crypto_handles.local_participant.as_ref() else {
            return true;
        };
        let remote_prefix = msg.message_identity.source_guid.prefix();

        match msg.message_class_id.as_str() {
            GMCLASSID_SECURITY_PARTICIPANT_CRYPTO_TOKENS => {
                let Some(remote_crypto) = crypto_handles
                    .remote_participants
                    .iter()
                    .find(|r| r.guid_prefix == remote_prefix)
                else {
                    return false;
                };
                let _ = crypto_plugin.set_remote_participant_crypto_tokens(
                    local_participant_crypto,
                    &remote_crypto.participant_crypto_handle,
                    msg.message_data.iter().cloned().map(CryptoToken).collect(),
                );
                true
            }
            GMCLASSID_SECURITY_DATAWRITER_CRYPTO_TOKENS => {
                // Volatile endpoints must never receive crypto tokens (Section 9.8.9.1).
                if msg.destination_endpoint_guid.entity_id()
                    == ENTITYID_P2P_BUILTIN_PARTICIPANT_VOLATILE_SECURE_READER
                    || msg.source_endpoint_guid.entity_id()
                        == ENTITYID_P2P_BUILTIN_PARTICIPANT_VOLATILE_SECURE_WRITER
                {
                    return true;
                }
                let Some(remote_crypto) = crypto_handles
                    .remote_participants
                    .iter()
                    .find(|r| r.guid_prefix == remote_prefix)
                else {
                    return false;
                };

                // Check builtin secure readers first, then application DataReaders.
                let dest_eid = msg.destination_endpoint_guid.entity_id();
                let src_eid = msg.source_endpoint_guid.entity_id();
                if let (Some((_, local_reader_crypto)), Some((_, _, remote_writer_crypto))) = (
                    crypto_handles
                        .local_builtin_readers
                        .iter()
                        .find(|(eid, _)| *eid == dest_eid),
                    remote_crypto
                        .matched_builtin_writers
                        .iter()
                        .find(|(l_eid, r_eid, _)| *l_eid == dest_eid && *r_eid == src_eid),
                ) {
                    let _ = crypto_plugin.set_remote_datawriter_crypto_tokens(
                        remote_writer_crypto,
                        local_reader_crypto,
                        msg.message_data.iter().cloned().map(CryptoToken).collect(),
                    );
                    return true;
                }

                if let (Some((_, local_reader_crypto)), Some((_, _, remote_writer_crypto))) = (
                    crypto_handles
                        .local_user_readers
                        .iter()
                        .find(|(g, _)| *g == msg.destination_endpoint_guid),
                    remote_crypto
                        .matched_user_writers
                        .iter()
                        .find(|(lr, rw, _)| {
                            *lr == msg.destination_endpoint_guid && *rw == msg.source_endpoint_guid
                        }),
                ) {
                    let _ = crypto_plugin.set_remote_datawriter_crypto_tokens(
                        remote_writer_crypto,
                        local_reader_crypto,
                        msg.message_data.iter().cloned().map(CryptoToken).collect(),
                    );
                    return true;
                }

                false
            }
            GMCLASSID_SECURITY_DATAREADER_CRYPTO_TOKENS => {
                // Volatile endpoints must never receive crypto tokens (Section 9.8.9.1).
                if msg.destination_endpoint_guid.entity_id()
                    == ENTITYID_P2P_BUILTIN_PARTICIPANT_VOLATILE_SECURE_WRITER
                    || msg.source_endpoint_guid.entity_id()
                        == ENTITYID_P2P_BUILTIN_PARTICIPANT_VOLATILE_SECURE_READER
                {
                    return true;
                }
                let Some(remote_crypto) = crypto_handles
                    .remote_participants
                    .iter()
                    .find(|r| r.guid_prefix == remote_prefix)
                else {
                    return false;
                };

                // Check builtin secure writers first, then application DataWriters.
                let dest_eid = msg.destination_endpoint_guid.entity_id();
                let src_eid = msg.source_endpoint_guid.entity_id();
                if let (Some((_, local_writer_crypto)), Some((_, _, remote_reader_crypto))) = (
                    crypto_handles
                        .local_builtin_writers
                        .iter()
                        .find(|(eid, _)| *eid == dest_eid),
                    remote_crypto
                        .matched_builtin_readers
                        .iter()
                        .find(|(l_eid, r_eid, _)| *l_eid == dest_eid && *r_eid == src_eid),
                ) {
                    let _ = crypto_plugin.set_remote_datareader_crypto_tokens(
                        remote_reader_crypto,
                        local_writer_crypto,
                        msg.message_data.iter().cloned().map(CryptoToken).collect(),
                    );
                    return true;
                }

                if let (Some((_, local_writer_crypto)), Some((_, _, remote_reader_crypto))) = (
                    crypto_handles
                        .local_user_writers
                        .iter()
                        .find(|(g, _)| *g == msg.destination_endpoint_guid),
                    remote_crypto
                        .matched_user_readers
                        .iter()
                        .find(|(lw, rr, _)| {
                            *lw == msg.destination_endpoint_guid && *rr == msg.source_endpoint_guid
                        }),
                ) {
                    let _ = crypto_plugin.set_remote_datareader_crypto_tokens(
                        remote_reader_crypto,
                        local_writer_crypto,
                        msg.message_data.iter().cloned().map(CryptoToken).collect(),
                    );
                    return true;
                }

                false
            }
            _ => true,
        }
    }

    /// Performs key revision generation and exchange (Sections 9.8.9.5 & 9.8.10.4).
    ///
    /// TODO(DDS-Security 9.8.9.5 / 9.8.10.4): Wire `AuthenticationListener::on_revoke_identity`
    /// and `AccessControlListener::on_revoke_permissions` into the participant event loop to
    /// invoke this operation when a remote participant's identity or permissions are revoked,
    /// and wait for `BuiltinParticipantVolatileMessageSecureWriter` acknowledgements (or timeout)
    /// before calling `activate_key_revision`.
    #[allow(dead_code)]
    pub(crate) fn revise_and_exchange_local_entity_keys<Crypto: Cryptographic>(
        &mut self,
        now: Time,
        transport_participant: &mut impl RtpsParticipant,
        crypto_plugin: &mut Crypto,
        crypto_handles: &CryptoHandles<Crypto>,
    ) -> Result<CryptoTransformKeyRevisionIntHolder, SecurityException> {
        let Some(local_participant_crypto) = crypto_handles.local_participant.as_ref() else {
            return Ok(0);
        };
        let key_revision = crypto_plugin.revise_local_entity_keys(local_participant_crypto)?;
        let is_rtps_axk_protected = self
            .security_info
            .as_ref()
            .is_some_and(|s| s.participant_security_config.is_rtps_axk_protected);
        let local_prefix = Guid::from(*self.domain_participant.instance_handle.as_ref()).prefix();

        let mut messages: Vec<(Guid, Guid, Guid, &'static str, CryptoTokenSeq)> = Vec::new();
        for remote in &crypto_handles.remote_participants {
            let remote_participant_guid = Guid::new(
                remote.guid_prefix,
                crate::transport::types::ENTITYID_PARTICIPANT,
            );
            if is_rtps_axk_protected {
                if let Ok(tokens) = crypto_plugin.create_local_participant_crypto_tokens(
                    local_participant_crypto,
                    &remote.participant_crypto_handle,
                    key_revision,
                ) {
                    messages.push((
                        remote_participant_guid,
                        GUID_UNKNOWN,
                        GUID_UNKNOWN,
                        GMCLASSID_SECURITY_PARTICIPANT_CRYPTO_TOKENS,
                        tokens,
                    ));
                }
            }
            for (local_eid, remote_eid, remote_reader_crypto) in &remote.matched_builtin_readers {
                if *local_eid == ENTITYID_P2P_BUILTIN_PARTICIPANT_VOLATILE_SECURE_WRITER {
                    continue;
                }
                if let Some((_, local_writer_crypto)) = crypto_handles
                    .local_builtin_writers
                    .iter()
                    .find(|(eid, _)| eid == local_eid)
                {
                    if let Ok(tokens) = crypto_plugin.create_local_datawriter_crypto_tokens(
                        local_writer_crypto,
                        remote_reader_crypto,
                        key_revision,
                    ) {
                        messages.push((
                            remote_participant_guid,
                            Guid::new(remote.guid_prefix, *remote_eid),
                            Guid::new(local_prefix, *local_eid),
                            GMCLASSID_SECURITY_DATAWRITER_CRYPTO_TOKENS,
                            tokens,
                        ));
                    }
                }
            }
            for (local_eid, remote_eid, remote_writer_crypto) in &remote.matched_builtin_writers {
                if *local_eid == ENTITYID_P2P_BUILTIN_PARTICIPANT_VOLATILE_SECURE_READER {
                    continue;
                }
                if let Some((_, local_reader_crypto)) = crypto_handles
                    .local_builtin_readers
                    .iter()
                    .find(|(eid, _)| eid == local_eid)
                {
                    if let Ok(tokens) = crypto_plugin.create_local_datareader_crypto_tokens(
                        local_reader_crypto,
                        remote_writer_crypto,
                        key_revision,
                    ) {
                        messages.push((
                            remote_participant_guid,
                            Guid::new(remote.guid_prefix, *remote_eid),
                            Guid::new(local_prefix, *local_eid),
                            GMCLASSID_SECURITY_DATAREADER_CRYPTO_TOKENS,
                            tokens,
                        ));
                    }
                }
            }
            for (local_writer_guid, remote_reader_guid, remote_reader_crypto) in
                &remote.matched_user_readers
            {
                if let Some((_, local_writer_crypto)) = crypto_handles
                    .local_user_writers
                    .iter()
                    .find(|(g, _)| g == local_writer_guid)
                {
                    if let Ok(tokens) = crypto_plugin.create_local_datawriter_crypto_tokens(
                        local_writer_crypto,
                        remote_reader_crypto,
                        key_revision,
                    ) {
                        messages.push((
                            remote_participant_guid,
                            *remote_reader_guid,
                            *local_writer_guid,
                            GMCLASSID_SECURITY_DATAWRITER_CRYPTO_TOKENS,
                            tokens,
                        ));
                    }
                }
            }
            for (local_reader_guid, remote_writer_guid, remote_writer_crypto) in
                &remote.matched_user_writers
            {
                if let Some((_, local_reader_crypto)) = crypto_handles
                    .local_user_readers
                    .iter()
                    .find(|(g, _)| g == local_reader_guid)
                {
                    if let Ok(tokens) = crypto_plugin.create_local_datareader_crypto_tokens(
                        local_reader_crypto,
                        remote_writer_crypto,
                        key_revision,
                    ) {
                        messages.push((
                            remote_participant_guid,
                            *remote_writer_guid,
                            *local_reader_guid,
                            GMCLASSID_SECURITY_DATAREADER_CRYPTO_TOKENS,
                            tokens,
                        ));
                    }
                }
            }
        }

        for (dest_p, dest_e, src_e, class_id, tokens) in messages {
            self.send_volatile_crypto_tokens(
                crypto_plugin,
                crypto_handles,
                dest_p,
                dest_e,
                src_e,
                class_id,
                tokens,
                now,
                transport_participant,
            );
        }

        crypto_plugin.activate_key_revision(local_participant_crypto, key_revision)?;
        Ok(key_revision)
    }
}

const CRYPTO_OVERHEAD_MARGIN: usize = 512;

impl<Crypto: Cryptographic> CryptoHandles<Crypto> {
    pub(crate) fn local_datawriter_handle(
        &self,
        writer_guid: Guid,
    ) -> Option<&<Crypto as CryptoKeyFactory>::DatawriterCryptoHandle> {
        self.local_builtin_writers
            .iter()
            .find(|(eid, _)| *eid == writer_guid.entity_id())
            .map(|(_, h)| h)
            .or_else(|| {
                self.local_user_writers
                    .iter()
                    .find(|(g, _)| *g == writer_guid)
                    .map(|(_, h)| h)
            })
    }

    pub(crate) fn local_datareader_handle(
        &self,
        reader_guid: Guid,
    ) -> Option<&<Crypto as CryptoKeyFactory>::DatareaderCryptoHandle> {
        self.local_builtin_readers
            .iter()
            .find(|(eid, _)| *eid == reader_guid.entity_id())
            .map(|(_, h)| h)
            .or_else(|| {
                self.local_user_readers
                    .iter()
                    .find(|(g, _)| *g == reader_guid)
                    .map(|(_, h)| h)
            })
    }

    pub(crate) fn remote_participant_handle(
        &self,
        prefix: GuidPrefix,
    ) -> Option<&<Crypto as CryptoKeyFactory>::ParticipantCryptoHandle> {
        self.remote_participants
            .iter()
            .find(|r| r.guid_prefix == prefix)
            .map(|r| &r.participant_crypto_handle)
    }

    pub(crate) fn remote_datareader_handle(
        &self,
        local_writer_guid: Guid,
        remote_reader_guid: Guid,
    ) -> Option<&<Crypto as CryptoKeyFactory>::DatareaderCryptoHandle> {
        let remote = self
            .remote_participants
            .iter()
            .find(|r| r.guid_prefix == remote_reader_guid.prefix())?;
        remote
            .matched_builtin_readers
            .iter()
            .find(|(w_eid, r_eid, _)| {
                *w_eid == local_writer_guid.entity_id() && *r_eid == remote_reader_guid.entity_id()
            })
            .map(|(_, _, h)| h)
            .or_else(|| {
                remote
                    .matched_user_readers
                    .iter()
                    .find(|(w_guid, r_guid, _)| {
                        *w_guid == local_writer_guid && *r_guid == remote_reader_guid
                    })
                    .map(|(_, _, h)| h)
            })
    }

    pub(crate) fn remote_datawriter_handle(
        &self,
        local_reader_guid: Guid,
        remote_writer_guid: Guid,
    ) -> Option<&<Crypto as CryptoKeyFactory>::DatawriterCryptoHandle> {
        let remote = self
            .remote_participants
            .iter()
            .find(|r| r.guid_prefix == remote_writer_guid.prefix())?;
        remote
            .matched_builtin_writers
            .iter()
            .find(|(r_eid, w_eid, _)| {
                *r_eid == local_reader_guid.entity_id() && *w_eid == remote_writer_guid.entity_id()
            })
            .map(|(_, _, h)| h)
            .or_else(|| {
                remote
                    .matched_user_writers
                    .iter()
                    .find(|(r_guid, w_guid, _)| {
                        *r_guid == local_reader_guid && *w_guid == remote_writer_guid
                    })
                    .map(|(_, _, h)| h)
            })
    }
}

/// Returns `true` if a builtin endpoint requires submessage protection (§9.8.9, §9.8.11).
pub(crate) fn is_builtin_submessage_protected(
    entity_id: EntityId,
    config: &ParticipantSecurityConfig,
) -> bool {
    match entity_id {
        ENTITYID_P2P_BUILTIN_PARTICIPANT_VOLATILE_SECURE_WRITER
        | ENTITYID_P2P_BUILTIN_PARTICIPANT_VOLATILE_SECURE_READER => true,
        ENTITYID_SPDP_RELIABLE_BUILTIN_PARTICIPANT_SECURE_WRITER
        | ENTITYID_SPDP_RELIABLE_BUILTIN_PARTICIPANT_SECURE_READER
        | ENTITYID_SEDP_BUILTIN_PUBLICATIONS_SECURE_WRITER
        | ENTITYID_SEDP_BUILTIN_PUBLICATIONS_SECURE_READER
        | ENTITYID_SEDP_BUILTIN_SUBSCRIPTIONS_SECURE_WRITER
        | ENTITYID_SEDP_BUILTIN_SUBSCRIPTIONS_SECURE_READER
        | ENTITYID_TL_SVC_REQ_SECURE_WRITER
        | ENTITYID_TL_SVC_REQ_SECURE_READER
        | ENTITYID_TL_SVC_REPLY_SECURE_WRITER
        | ENTITYID_TL_SVC_REPLY_SECURE_READER => config.is_discovery_protected,
        ENTITYID_P2P_BUILTIN_PARTICIPANT_MESSAGE_SECURE_WRITER
        | ENTITYID_P2P_BUILTIN_PARTICIPANT_MESSAGE_SECURE_READER => config.is_liveliness_protected,
        _ => false,
    }
}

/// Returns `true` if the entity sends/receives RTPS bootstrapping messages (§7.5.7, §7.5.12).
pub(crate) fn is_bootstrapping_entity(entity_id: EntityId) -> bool {
    matches!(
        entity_id,
        crate::dcps::dcps_domain_participant::builtin_constants::ENTITYID_SPDP_BUILTIN_PARTICIPANT_WRITER
            | crate::dcps::dcps_domain_participant::builtin_constants::ENTITYID_SPDP_BUILTIN_PARTICIPANT_READER
            | crate::security::builtin_constants::ENTITYID_P2P_BUILTIN_PARTICIPANT_STATELESS_WRITER
            | crate::security::builtin_constants::ENTITYID_P2P_BUILTIN_PARTICIPANT_STATELESS_READER
            | ENTITYID_P2P_BUILTIN_PARTICIPANT_VOLATILE_SECURE_WRITER
            | ENTITYID_P2P_BUILTIN_PARTICIPANT_VOLATILE_SECURE_READER
    )
}

/// Encodes a serialized payload using `CryptoTransform::encode_serialized_payload` (§9.5.1.10.1).
/// Returns `(encoded_payload, extra_inline_qos)` or `None` on missing handle or `SecurityException`.
pub(crate) fn encode_payload<Crypto: Cryptographic>(
    plain_payload: &[u8],
    local_writer_guid: Guid,
    crypto_plugin: &mut Crypto,
    crypto_handles: &CryptoHandles<Crypto>,
) -> Option<(Vec<u8>, Vec<u8>)> {
    let writer_handle = crypto_handles.local_datawriter_handle(local_writer_guid)?;
    let mut encoded_buf = alloc::vec![0u8; plain_payload.len() + CRYPTO_OVERHEAD_MARGIN];
    let mut extra_qos_buf = alloc::vec![0u8; CRYPTO_OVERHEAD_MARGIN];
    match crypto_plugin.encode_serialized_payload(
        plain_payload,
        writer_handle,
        &mut encoded_buf,
        &mut extra_qos_buf,
    ) {
        Ok(out) => {
            encoded_buf.truncate(out.encoded_buffer_len);
            extra_qos_buf.truncate(out.extra_inline_qos_len);
            Some((encoded_buf, extra_qos_buf))
        }
        Err(err) => {
            tracing::warn!(?local_writer_guid, ?err, "encode_serialized_payload failed");
            None
        }
    }
}

/// Encodes a DataWriter submessage using `CryptoTransform::encode_datawriter_submessage` (§9.5.1.10.2).
/// Returns the encoded submessage bytes, or `None` on missing handle or `SecurityException`.
pub(crate) fn encode_writer_submessage<Crypto: Cryptographic>(
    plain_submessage: &[u8],
    local_writer_guid: Guid,
    remote_reader_guid: Guid,
    crypto_plugin: &mut Crypto,
    crypto_handles: &CryptoHandles<Crypto>,
) -> Option<Vec<u8>> {
    let writer_handle = crypto_handles.local_datawriter_handle(local_writer_guid)?;
    let reader_handle =
        crypto_handles.remote_datareader_handle(local_writer_guid, remote_reader_guid)?;
    let receiving_list = core::slice::from_ref(reader_handle);
    let mut encoded_buf = alloc::vec![0u8; plain_submessage.len() + CRYPTO_OVERHEAD_MARGIN];
    match crypto_plugin.encode_datawriter_submessage(
        plain_submessage,
        writer_handle,
        receiving_list,
        0,
        &mut encoded_buf,
    ) {
        Ok(out) => {
            encoded_buf.truncate(out.encoded_rtps_submessage_len);
            Some(encoded_buf)
        }
        Err(err) => {
            tracing::warn!(
                ?local_writer_guid,
                ?remote_reader_guid,
                ?err,
                "encode_datawriter_submessage failed"
            );
            None
        }
    }
}

/// Encodes a DataReader submessage using `CryptoTransform::encode_datareader_submessage` (§9.5.1.10.3).
/// Returns the encoded submessage bytes, or `None` on missing handle or `SecurityException`.
pub(crate) fn encode_reader_submessage<Crypto: Cryptographic>(
    plain_submessage: &[u8],
    local_reader_guid: Guid,
    remote_writer_guid: Guid,
    crypto_plugin: &mut Crypto,
    crypto_handles: &CryptoHandles<Crypto>,
) -> Option<Vec<u8>> {
    let reader_handle = crypto_handles.local_datareader_handle(local_reader_guid)?;
    let writer_handle =
        crypto_handles.remote_datawriter_handle(local_reader_guid, remote_writer_guid)?;
    let receiving_list = core::slice::from_ref(writer_handle);
    let mut encoded_buf = alloc::vec![0u8; plain_submessage.len() + CRYPTO_OVERHEAD_MARGIN];
    match crypto_plugin.encode_datareader_submessage(
        plain_submessage,
        reader_handle,
        receiving_list,
        &mut encoded_buf,
    ) {
        Ok(len) => {
            encoded_buf.truncate(len);
            Some(encoded_buf)
        }
        Err(err) => {
            tracing::warn!(
                ?local_reader_guid,
                ?remote_writer_guid,
                ?err,
                "encode_datareader_submessage failed"
            );
            None
        }
    }
}

/// Serializes an RTPS message and conditionally encodes it with `encode_rtps_message` (§9.5.1.10.4, §9.8.11).
///
/// - For bootstrapping messages (`SPDP`, `ParticipantStatelessMessage`, `ParticipantVolatileMessageSecure`):
///   encodes only if `is_rtps_psk_protected == true`, with `transform_with_psk = true`.
/// - For non-bootstrapping messages:
///   encodes if `is_rtps_axk_protected == true` (`transform_with_psk = false`) or if
///   `is_rtps_psk_protected == true` (`transform_with_psk = true`).
///
/// Returns:
/// - `Ok(Some(encoded))` if the plugin produced an encoded RTPS message to send.
/// - `Ok(None)` if no encoding is needed (caller should send the original plain message).
/// - `Err(())` if encoding failed or a required crypto handle was missing (caller should drop).
#[allow(clippy::too_many_arguments)]
pub(crate) fn encode_rtps_message_if_needed<Crypto: Cryptographic>(
    plain_rtps_message: &[u8],
    destination_prefix: Option<GuidPrefix>,
    is_bootstrapping: bool,
    crypto_plugin: &mut Crypto,
    crypto_handles: &CryptoHandles<Crypto>,
    participant_security_config: &ParticipantSecurityConfig,
) -> Result<Option<Vec<u8>>, ()> {
    let transform_with_psk = if is_bootstrapping {
        if participant_security_config.is_rtps_psk_protected {
            true
        } else {
            return Ok(None);
        }
    } else if participant_security_config.is_rtps_axk_protected {
        false
    } else if participant_security_config.is_rtps_psk_protected {
        true
    } else {
        return Ok(None);
    };

    let Some(local_participant_handle) = crypto_handles.local_participant.as_ref() else {
        return Err(());
    };

    let receiving_list = match destination_prefix {
        Some(prefix) => match crypto_handles.remote_participant_handle(prefix) {
            Some(h) => core::slice::from_ref(h),
            None if transform_with_psk => &[],
            None => {
                tracing::warn!(
                    ?prefix,
                    "Missing remote participant crypto handle for RTPS encoding"
                );
                return Err(());
            }
        },
        None => &[],
    };

    let mut encoded_buf = alloc::vec![0u8; plain_rtps_message.len() + CRYPTO_OVERHEAD_MARGIN];
    match crypto_plugin.encode_rtps_message(
        plain_rtps_message,
        local_participant_handle,
        receiving_list,
        0,
        transform_with_psk,
        &mut encoded_buf,
    ) {
        Ok(Some(out)) => {
            encoded_buf.truncate(out.encoded_rtps_message_len);
            Ok(Some(encoded_buf))
        }
        Ok(None) => Ok(None),
        Err(err) => {
            tracing::warn!(?destination_prefix, ?err, "encode_rtps_message failed");
            Err(())
        }
    }
}

/// Decodes an incoming RTPS message if its first submessage is `SRTPS_PREFIX` (0x33) (§9.5.1.10.5, §9.8.11).
///
/// Returns:
/// - `Ok(Some(plain_rtps_message))` if `SRTPS_PREFIX` was present and decoding succeeded.
/// - `Ok(None)` if the message did not start with `SRTPS_PREFIX` (unprotected RTPS message).
/// - `Err(())` if `SRTPS_PREFIX` was present but decoding failed or required handles were missing.
pub(crate) fn decode_rtps_message_if_protected<Crypto: Cryptographic>(
    data_message: &[u8],
    source_guid_prefix: GuidPrefix,
    pre_shared_key_flag: bool,
    crypto_plugin: &mut Crypto,
    crypto_handles: &CryptoHandles<Crypto>,
) -> Result<Option<Vec<u8>>, ()> {
    let Some(local_participant_handle) = crypto_handles.local_participant.as_ref() else {
        tracing::warn!(
            ?source_guid_prefix,
            "Missing local participant crypto handle for RTPS decoding"
        );
        return Err(());
    };
    let remote_participant_handle = crypto_handles
        .remote_participant_handle(source_guid_prefix)
        .or(if pre_shared_key_flag {
            Some(local_participant_handle)
        } else {
            None
        });
    let Some(remote_participant_handle) = remote_participant_handle else {
        tracing::warn!(
            ?source_guid_prefix,
            "Missing remote participant crypto handle for RTPS decoding"
        );
        return Err(());
    };

    let mut plain_buf = alloc::vec![0u8; data_message.len() + CRYPTO_OVERHEAD_MARGIN];
    match crypto_plugin.decode_rtps_message(
        data_message,
        local_participant_handle,
        remote_participant_handle,
        &mut plain_buf,
    ) {
        Ok(plain_len) => {
            plain_buf.truncate(plain_len);
            Ok(Some(plain_buf))
        }
        Err(err) => {
            tracing::warn!(?source_guid_prefix, ?err, "decode_rtps_message failed");
            Err(())
        }
    }
}

/// Preprocesses and decodes a `[SEC_PREFIX, middle, optional SEC_POSTFIX]` secure submessage group
/// (§9.5.1.10.6–8, §9.8.11).
/// Returns the decoded plain submessage bytes, or `None` if decoding failed or category is ignored.
pub(crate) fn decode_secure_submessage_group<Crypto: Cryptographic>(
    raw_group: &[u8],
    source_guid_prefix: GuidPrefix,
    crypto_plugin: &mut Crypto,
    crypto_handles: &CryptoHandles<Crypto>,
) -> Option<Vec<u8>> {
    let local_participant_handle = crypto_handles.local_participant.as_ref()?;
    let remote_participant_handle = crypto_handles.remote_participant_handle(source_guid_prefix)?;

    let preprocessed = match crypto_plugin.preprocess_secure_submsg(
        raw_group,
        local_participant_handle,
        remote_participant_handle,
    ) {
        Ok(out) => out,
        Err(err) => {
            tracing::warn!(?source_guid_prefix, ?err, "preprocess_secure_submsg failed");
            return None;
        }
    };

    let mut plain_buf = alloc::vec![0u8; raw_group.len() + CRYPTO_OVERHEAD_MARGIN];
    match preprocessed.secure_submessage_category {
        crate::security::types::SecureSubmessageCategory::DatawriterSubmessage => {
            match crypto_plugin.decode_datawriter_submessage(
                raw_group,
                &preprocessed.datareader_crypto,
                &preprocessed.datawriter_crypto,
                &mut plain_buf,
            ) {
                Ok(plain_len) => {
                    plain_buf.truncate(plain_len);
                    Some(plain_buf)
                }
                Err(err) => {
                    tracing::warn!(
                        ?source_guid_prefix,
                        ?err,
                        "decode_datawriter_submessage failed"
                    );
                    None
                }
            }
        }
        crate::security::types::SecureSubmessageCategory::DatareaderSubmessage => {
            match crypto_plugin.decode_datareader_submessage(
                raw_group,
                &preprocessed.datawriter_crypto,
                &preprocessed.datareader_crypto,
                &mut plain_buf,
            ) {
                Ok(plain_len) => {
                    plain_buf.truncate(plain_len);
                    Some(plain_buf)
                }
                Err(err) => {
                    tracing::warn!(
                        ?source_guid_prefix,
                        ?err,
                        "decode_datareader_submessage failed"
                    );
                    None
                }
            }
        }
        crate::security::types::SecureSubmessageCategory::InfoSubmessage => None,
    }
}

/// Decodes a `CryptoContent` serialized payload using borrowed `inline_qos` bytes (§9.5.1.10.9).
/// Returns the decoded plain payload bytes, or `None` on missing handle or `SecurityException`.
pub(crate) fn decode_payload<Crypto: Cryptographic>(
    encoded_payload: &[u8],
    inline_qos: &[u8],
    local_reader_guid: Guid,
    remote_writer_guid: Guid,
    crypto_plugin: &mut Crypto,
    crypto_handles: &CryptoHandles<Crypto>,
) -> Option<Vec<u8>> {
    let reader_handle = crypto_handles.local_datareader_handle(local_reader_guid)?;
    let writer_handle =
        crypto_handles.remote_datawriter_handle(local_reader_guid, remote_writer_guid)?;
    let mut plain_buf = alloc::vec![0u8; encoded_payload.len() + CRYPTO_OVERHEAD_MARGIN];
    match crypto_plugin.decode_serialized_payload(
        encoded_payload,
        inline_qos,
        reader_handle,
        writer_handle,
        &mut plain_buf,
    ) {
        Ok(plain_len) => {
            plain_buf.truncate(plain_len);
            Some(plain_buf)
        }
        Err(err) => {
            tracing::warn!(
                ?local_reader_guid,
                ?remote_writer_guid,
                ?err,
                "decode_serialized_payload failed"
            );
            None
        }
    }
}
