use alloc::{vec, vec::Vec};

use crate::{
    builtin_topics::{
        ParticipantBuiltinTopicData, PublicationBuiltinTopicData, SubscriptionBuiltinTopicData,
        TopicBuiltinTopicData,
    },
    dcps::{
        builtin_topics::{MessageIdentity, ParticipantGenericMessage},
        dcps_domain_participant::{
            crypto_methods::CryptoHandles,
            participant_entity::{
                DcpsDomainParticipant, DiscoveredParticipantInfo, RemoteAuthPhase,
            },
        },
    },
    infrastructure::{
        domain::DomainId,
        instance::InstanceHandle,
        time::{Duration, Time},
    },
    rtps::types::ChangeKind,
    security::{
        builtin_constants::{
            ENTITYID_P2P_BUILTIN_PARTICIPANT_STATELESS_READER,
            ENTITYID_P2P_BUILTIN_PARTICIPANT_STATELESS_WRITER, GMCLASSID_SECURITY_AUTH_HANDSHAKE,
            GMCLASSID_SECURITY_AUTH_REQUEST,
        },
        plugins::{
            access_control::AccessControl,
            authentication::{Authentication, ValidationResult},
            cryptographic::Cryptographic,
        },
        types::{
            AuthRequestMessageToken, AuthenticatedPeerCredentialToken, DataHolder,
            HandshakeMessageToken,
        },
    },
    transport::{
        interface::RtpsParticipant,
        types::{GUID_UNKNOWN, Guid, GuidPrefix},
    },
    xtypes::{
        serializer::{serialize_cdr1_be, serialize_cdr2_le},
        type_support::TypeSupport,
    },
};

const AUTH_RETRY_INTERVAL: Duration = Duration::new(0, 500_000_000);
const MAX_AUTH_RETRIES: u32 = 5;

/// Per-remote-participant opaque security handles owned by the participant task.
pub struct RemoteParticipantSecurityHandles<Auth: Authentication, Access: AccessControl> {
    pub guid_prefix: GuidPrefix,
    pub remote_identity_handle: Option<Auth::IdentityHandle>,
    pub handshake_handle: Option<Auth::HandshakeHandle>,
    pub shared_secret_handle: Option<Auth::SharedSecretHandle>,
    pub remote_permissions_handle: Option<Access::PermissionsHandle>,
}

fn remote_handles_mut<Auth: Authentication, Access: AccessControl>(
    remote_handles: &mut Vec<RemoteParticipantSecurityHandles<Auth, Access>>,
    prefix: GuidPrefix,
) -> &mut RemoteParticipantSecurityHandles<Auth, Access> {
    if let Some(pos) = remote_handles.iter().position(|r| r.guid_prefix == prefix) {
        &mut remote_handles[pos]
    } else {
        remote_handles.push(RemoteParticipantSecurityHandles {
            guid_prefix: prefix,
            remote_identity_handle: None,
            handshake_handle: None,
            shared_secret_handle: None,
            remote_permissions_handle: None,
        });
        remote_handles.last_mut().unwrap()
    }
}

pub(crate) fn remove_remote_handles<Auth: Authentication, Access: AccessControl>(
    remote_handles: &mut Vec<RemoteParticipantSecurityHandles<Auth, Access>>,
    prefix: GuidPrefix,
) {
    remote_handles.retain(|r| r.guid_prefix != prefix);
}

/// Checks AccessControl permissions before matching a local `DataWriter` with a
/// discovered remote `DataReader` (Sections 9.8.8.1, 9.8.8.2, 9.4.2.9.11, 9.4.2.9.13).
/// Returns `Some(relay_only)` if matching is allowed, or `None` if denied.
#[allow(clippy::too_many_arguments)]
pub(crate) fn check_remote_datareader_access<Auth: Authentication, Access: AccessControl>(
    local_prefix: GuidPrefix,
    domain_id: DomainId,
    security_enabled: bool,
    is_read_protected: bool,
    discovered_participant_list: &[DiscoveredParticipantInfo],
    remote_reader_guid: Guid,
    local_publication_data: &PublicationBuiltinTopicData,
    remote_subscription_data: &SubscriptionBuiltinTopicData,
    access_control_plugin: Option<&mut Access>,
    local_permissions_handle: Option<&Access::PermissionsHandle>,
    remote_handles: &[RemoteParticipantSecurityHandles<Auth, Access>],
) -> Option<bool> {
    if !security_enabled || remote_reader_guid.prefix() == local_prefix {
        return Some(false);
    }
    let is_remote_authenticated = discovered_participant_list
        .iter()
        .any(|p| p.guid_prefix == remote_reader_guid.prefix() && p.is_authenticated);
    if !is_remote_authenticated {
        return if is_read_protected { None } else { Some(false) };
    }
    if !is_read_protected {
        return Some(false);
    }
    let Some(access_control) = access_control_plugin else {
        return Some(false);
    };
    let remote_perm = remote_handles
        .iter()
        .find(|r| r.guid_prefix == remote_reader_guid.prefix())
        .and_then(|r| r.remote_permissions_handle.as_ref())?;
    let out = access_control
        .check_remote_datareader(remote_perm, domain_id, remote_subscription_data)
        .ok()?;
    if let Some(local_perm) = local_permissions_handle {
        access_control
            .check_local_datawriter_match(
                local_perm,
                remote_perm,
                local_publication_data,
                remote_subscription_data,
            )
            .ok()?;
    }
    Some(out.relay_only)
}

/// Checks AccessControl permissions before matching a local `DataReader` with a
/// discovered remote `DataWriter` (Sections 9.8.8.1, 9.8.8.2, 9.4.2.9.10, 9.4.2.9.14).
#[allow(clippy::too_many_arguments)]
pub(crate) fn check_remote_datawriter_access<Auth: Authentication, Access: AccessControl>(
    local_prefix: GuidPrefix,
    domain_id: DomainId,
    security_enabled: bool,
    is_write_protected: bool,
    discovered_participant_list: &[DiscoveredParticipantInfo],
    remote_writer_guid: Guid,
    local_subscription_data: &SubscriptionBuiltinTopicData,
    remote_publication_data: &PublicationBuiltinTopicData,
    access_control_plugin: Option<&mut Access>,
    local_permissions_handle: Option<&Access::PermissionsHandle>,
    remote_handles: &[RemoteParticipantSecurityHandles<Auth, Access>],
) -> bool {
    if !security_enabled || remote_writer_guid.prefix() == local_prefix {
        return true;
    }
    let is_remote_authenticated = discovered_participant_list
        .iter()
        .any(|p| p.guid_prefix == remote_writer_guid.prefix() && p.is_authenticated);
    if !is_remote_authenticated {
        return !is_write_protected;
    }
    if !is_write_protected {
        return true;
    }
    let Some(access_control) = access_control_plugin else {
        return true;
    };
    let Some(remote_perm) = remote_handles
        .iter()
        .find(|r| r.guid_prefix == remote_writer_guid.prefix())
        .and_then(|r| r.remote_permissions_handle.as_ref())
    else {
        return false;
    };
    if access_control
        .check_remote_datawriter(remote_perm, domain_id, remote_publication_data)
        .is_err()
    {
        return false;
    }
    if let Some(local_perm) = local_permissions_handle {
        if access_control
            .check_local_datareader_match(
                local_perm,
                remote_perm,
                local_subscription_data,
                remote_publication_data,
            )
            .is_err()
        {
            return false;
        }
    }
    true
}

/// Checks instance-level AccessControl permissions (`check_remote_datawriter_register_instance`
/// and `check_remote_datawriter_dispose_instance`) when receiving a sample from a remote
/// `DataWriter` on a write-protected `DataReader` (Section 9.8.8.2 Figure 27).
#[allow(clippy::too_many_arguments)]
pub(crate) fn check_remote_datawriter_instance_access<
    Auth: Authentication,
    Access: AccessControl,
>(
    local_prefix: GuidPrefix,
    security_enabled: bool,
    is_write_protected: bool,
    discovered_participant_list: &[DiscoveredParticipantInfo],
    writer_guid: Guid,
    change_kind: ChangeKind,
    instance_exists: bool,
    local_subscription_data: &SubscriptionBuiltinTopicData,
    instance_handle: &InstanceHandle,
    access_control_plugin: Option<&mut Access>,
    remote_handles: &[RemoteParticipantSecurityHandles<Auth, Access>],
) -> bool {
    if !security_enabled || !is_write_protected || writer_guid.prefix() == local_prefix {
        return true;
    }
    let Some(access_control) = access_control_plugin else {
        return true;
    };
    let is_remote_authenticated = discovered_participant_list
        .iter()
        .any(|p| p.guid_prefix == writer_guid.prefix() && p.is_authenticated);
    if !is_remote_authenticated {
        return true;
    }
    let Some(remote_perm) = remote_handles
        .iter()
        .find(|r| r.guid_prefix == writer_guid.prefix())
        .and_then(|r| r.remote_permissions_handle.as_ref())
    else {
        return false;
    };
    let publication_handle = InstanceHandle::new(writer_guid.into());
    if matches!(change_kind, ChangeKind::Alive | ChangeKind::AliveFiltered) && !instance_exists {
        access_control
            .check_remote_datawriter_register_instance(
                remote_perm,
                local_subscription_data,
                &publication_handle,
                instance_handle,
            )
            .is_ok()
    } else if matches!(
        change_kind,
        ChangeKind::NotAliveDisposed | ChangeKind::NotAliveDisposedUnregistered
    ) && instance_exists
    {
        access_control
            .check_remote_datawriter_dispose_instance(
                remote_perm,
                local_subscription_data,
                &publication_handle,
                instance_handle,
            )
            .is_ok()
    } else {
        true
    }
}

impl DcpsDomainParticipant {
    fn local_participant_guid(&self) -> Guid {
        Guid::from(<[u8; 16]>::from(self.domain_participant.instance_handle))
    }

    fn serialized_local_participant_data(&self) -> Vec<u8> {
        let participant_data = self.participant_builtin_topic_data();
        serialize_cdr1_be(&participant_data.create_dynamic_sample()).unwrap_or_default()
    }

    fn write_stateless_message(
        &mut self,
        msg: &ParticipantGenericMessage,
        now: Time,
        transport_participant: &mut impl RtpsParticipant,
    ) {
        if let Ok(serialized_data) = serialize_cdr2_le(&msg.clone().create_dynamic_sample()) {
            if let Some(w) = &mut self
                .domain_participant
                .builtin_publisher
                .participant_stateless_message_writer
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
                super::communication_methods::write_stateless_writer_messages(
                    w,
                    transport_participant,
                );
            }
        }
    }

    fn send_stateless_security_message(
        &mut self,
        destination_participant_guid: Guid,
        related_message_identity: MessageIdentity,
        message_class_id: &str,
        token: DataHolder,
        now: Time,
        transport_participant: &mut impl RtpsParticipant,
    ) -> Option<ParticipantGenericMessage> {
        let local_guid = self.local_participant_guid();
        let seq = {
            let sec = self.security_info.as_mut()?;
            let s = sec.next_auth_message_seq;
            sec.next_auth_message_seq += 1;
            s
        };
        let msg = ParticipantGenericMessage::new(
            MessageIdentity::new(local_guid, seq),
            related_message_identity,
            destination_participant_guid,
            Guid::new(
                destination_participant_guid.prefix(),
                ENTITYID_P2P_BUILTIN_PARTICIPANT_STATELESS_READER,
            ),
            Guid::new(
                local_guid.prefix(),
                ENTITYID_P2P_BUILTIN_PARTICIPANT_STATELESS_WRITER,
            ),
            message_class_id.into(),
            vec![token],
        );
        self.write_stateless_message(&msg, now, transport_participant);
        Some(msg)
    }

    fn maybe_send_auth_request_token(
        &mut self,
        remote_guid: Guid,
        token: AuthRequestMessageToken,
        now: Time,
        transport_participant: &mut impl RtpsParticipant,
    ) {
        if !token.0.class_id.is_empty() {
            self.send_stateless_security_message(
                remote_guid,
                MessageIdentity::default(),
                GMCLASSID_SECURITY_AUTH_REQUEST,
                token.0,
                now,
                transport_participant,
            );
        }
    }

    fn find_discovered_mut(
        &mut self,
        prefix: GuidPrefix,
    ) -> Option<&mut DiscoveredParticipantInfo> {
        self.domain_participant
            .discovered_participant_list
            .iter_mut()
            .find(|p| p.guid_prefix == prefix)
    }

    #[allow(clippy::too_many_arguments)]
    fn complete_remote_authentication<
        Auth: Authentication,
        Access: AccessControl,
        Crypto: Cryptographic,
    >(
        &mut self,
        remote_guid: Guid,
        now: Time,
        transport_participant: &mut impl RtpsParticipant,
        remote_handles: &mut Vec<RemoteParticipantSecurityHandles<Auth, Access>>,
        crypto_plugin: Option<&mut Crypto>,
        crypto_handles: &mut CryptoHandles<Crypto>,
    ) {
        let spdp_data = if let Some(p) = self.find_discovered_mut(remote_guid.prefix()) {
            p.is_authenticated = true;
            p.auth.phase = RemoteAuthPhase::Authenticated;
            p.auth.retry_at = None;
            Some(p.spdp_data.clone())
        } else {
            None
        };
        if let Some(data) = spdp_data {
            self.match_regular_builtin_endpoints(&data);
            self.add_matched_security_builtin_endpoints(&data, true);
            if let Some(crypto) = crypto_plugin {
                if !self.register_matched_remote_participant_crypto(
                    remote_guid,
                    &data,
                    now,
                    transport_participant,
                    remote_handles,
                    crypto,
                    crypto_handles,
                ) {
                    self.reject_remote_participant_access(
                        remote_guid,
                        now,
                        remote_handles,
                        Some(crypto),
                        crypto_handles,
                    );
                }
            }
        }
    }

    fn fail_remote_authentication<
        Auth: Authentication,
        Access: AccessControl,
        Crypto: Cryptographic,
    >(
        &mut self,
        remote_guid: Guid,
        now: Time,
        remote_handles: &mut Vec<RemoteParticipantSecurityHandles<Auth, Access>>,
        crypto_plugin: Option<&mut Crypto>,
        crypto_handles: &mut CryptoHandles<Crypto>,
    ) {
        let allow_unauth = self.security_info.as_ref().is_some_and(|s| {
            s.participant_security_config
                .allow_unauthenticated_participants
        });
        if allow_unauth {
            let spdp_data = if let Some(p) = self.find_discovered_mut(remote_guid.prefix()) {
                p.auth.phase = RemoteAuthPhase::Failed;
                p.auth.retry_at = None;
                Some(p.spdp_data.clone())
            } else {
                None
            };
            if let Some(data) = spdp_data {
                self.match_regular_builtin_endpoints(&data);
            }
        } else {
            remove_remote_handles(remote_handles, remote_guid.prefix());
            if let Some(crypto) = crypto_plugin {
                self.unregister_remote_participant_crypto(
                    remote_guid.prefix(),
                    crypto,
                    crypto_handles,
                );
            }
            self.remove_discovered_participant(&InstanceHandle::new(remote_guid.into()), now);
        }
    }

    pub(crate) fn reject_remote_participant_access<
        Auth: Authentication,
        Access: AccessControl,
        Crypto: Cryptographic,
    >(
        &mut self,
        remote_guid: Guid,
        now: Time,
        remote_handles: &mut Vec<RemoteParticipantSecurityHandles<Auth, Access>>,
        crypto_plugin: Option<&mut Crypto>,
        crypto_handles: &mut CryptoHandles<Crypto>,
    ) {
        let handle = InstanceHandle::new(remote_guid.into());
        remove_remote_handles(remote_handles, remote_guid.prefix());
        if let Some(crypto) = crypto_plugin {
            self.unregister_remote_participant_crypto(remote_guid.prefix(), crypto, crypto_handles);
        }
        self.domain_participant.ignored_participants.insert(handle);
        self.remove_discovered_participant(&handle, now);
    }

    #[allow(clippy::too_many_arguments)]
    fn authorize_remote_participant<
        Auth: Authentication,
        Access: AccessControl,
        Crypto: Cryptographic,
    >(
        &mut self,
        remote_guid: Guid,
        now: Time,
        transport_participant: &mut impl RtpsParticipant,
        auth_plugin: &mut Auth,
        local_identity_handle: &Auth::IdentityHandle,
        access_control_plugin: Option<&mut Access>,
        peer_credential_token: Option<AuthenticatedPeerCredentialToken>,
        remote_handles: &mut Vec<RemoteParticipantSecurityHandles<Auth, Access>>,
        crypto_plugin: Option<&mut Crypto>,
        crypto_handles: &mut CryptoHandles<Crypto>,
    ) {
        let is_access_protected = self
            .security_info
            .as_ref()
            .is_some_and(|s| s.participant_security_config.is_access_protected);

        let Some((remote_permissions_token, participant_data)) =
            self.find_discovered_mut(remote_guid.prefix()).map(|p| {
                (
                    p.dds_participant_data
                        .permissions_token
                        .clone()
                        .unwrap_or_default(),
                    p.dds_participant_data.clone(),
                )
            })
        else {
            return;
        };

        if let Some(access_control) = access_control_plugin {
            match peer_credential_token {
                None => {
                    if is_access_protected {
                        self.reject_remote_participant_access(
                            remote_guid,
                            now,
                            remote_handles,
                            crypto_plugin,
                            crypto_handles,
                        );
                        return;
                    }
                }
                Some(credential_token) => {
                    let perm_result = {
                        let Some(remote_identity_handle) = remote_handles
                            .iter()
                            .find(|r| r.guid_prefix == remote_guid.prefix())
                            .and_then(|r| r.remote_identity_handle.as_ref())
                        else {
                            if is_access_protected {
                                self.reject_remote_participant_access(
                                    remote_guid,
                                    now,
                                    remote_handles,
                                    crypto_plugin,
                                    crypto_handles,
                                );
                                return;
                            }
                            self.complete_remote_authentication(
                                remote_guid,
                                now,
                                transport_participant,
                                remote_handles,
                                crypto_plugin,
                                crypto_handles,
                            );
                            return;
                        };
                        access_control.validate_remote_permissions(
                            auth_plugin,
                            local_identity_handle,
                            remote_identity_handle,
                            remote_permissions_token,
                            credential_token,
                        )
                    };

                    match perm_result {
                        Ok(remote_permissions_handle) => {
                            if is_access_protected
                                && access_control
                                    .check_remote_participant(
                                        &remote_permissions_handle,
                                        self.domain_participant.domain_id,
                                        &participant_data,
                                    )
                                    .is_err()
                            {
                                self.reject_remote_participant_access(
                                    remote_guid,
                                    now,
                                    remote_handles,
                                    crypto_plugin,
                                    crypto_handles,
                                );
                                return;
                            }
                            remote_handles_mut(remote_handles, remote_guid.prefix())
                                .remote_permissions_handle = Some(remote_permissions_handle);
                        }
                        Err(_) => {
                            if is_access_protected {
                                self.reject_remote_participant_access(
                                    remote_guid,
                                    now,
                                    remote_handles,
                                    crypto_plugin,
                                    crypto_handles,
                                );
                                return;
                            }
                        }
                    }
                }
            }
        }

        self.complete_remote_authentication(
            remote_guid,
            now,
            transport_participant,
            remote_handles,
            crypto_plugin,
            crypto_handles,
        );
    }

    /// Re-checks `check_remote_participant` on a QoS update for an already-authenticated
    /// remote participant (Section 9.4.2.9.9). Returns `false` if access is denied and
    /// the participant was removed/ignored.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn check_remote_participant_qos_update<
        Auth: Authentication,
        Access: AccessControl,
        Crypto: Cryptographic,
    >(
        &mut self,
        remote_guid: Guid,
        updated_participant_data: &ParticipantBuiltinTopicData,
        now: Time,
        access_control_plugin: Option<&mut Access>,
        remote_handles: &mut Vec<RemoteParticipantSecurityHandles<Auth, Access>>,
        crypto_plugin: Option<&mut Crypto>,
        crypto_handles: &mut CryptoHandles<Crypto>,
    ) -> bool {
        let is_access_protected = self
            .security_info
            .as_ref()
            .is_some_and(|s| s.participant_security_config.is_access_protected);
        if !is_access_protected {
            return true;
        }
        let Some(access_control) = access_control_plugin else {
            return true;
        };
        let is_allowed = remote_handles
            .iter()
            .find(|r| r.guid_prefix == remote_guid.prefix())
            .and_then(|r| r.remote_permissions_handle.as_ref())
            .is_some_and(|perm_handle| {
                access_control
                    .check_remote_participant(
                        perm_handle,
                        self.domain_participant.domain_id,
                        updated_participant_data,
                    )
                    .is_ok()
            });
        if !is_allowed {
            self.reject_remote_participant_access(
                remote_guid,
                now,
                remote_handles,
                crypto_plugin,
                crypto_handles,
            );
            return false;
        }
        true
    }

    /// Checks `check_remote_topic` for a topic announced by an authenticated remote
    /// participant (Section 9.8.7 / 9.4.2.9.12). Returns `false` if the topic should
    /// be ignored.
    pub(crate) fn check_remote_topic_access<Auth: Authentication, Access: AccessControl>(
        &self,
        writer_guid_prefix: GuidPrefix,
        topic_data: &TopicBuiltinTopicData,
        access_control_plugin: Option<&mut Access>,
        remote_handles: &[RemoteParticipantSecurityHandles<Auth, Access>],
    ) -> bool {
        if writer_guid_prefix == self.local_participant_guid().prefix() {
            return true;
        }
        if self.security_info.is_none() {
            return true;
        }
        let Some(access_control) = access_control_plugin else {
            return true;
        };
        let is_remote_authenticated = self
            .domain_participant
            .discovered_participant_list
            .iter()
            .any(|p| p.guid_prefix == writer_guid_prefix && p.is_authenticated);
        if !is_remote_authenticated {
            return true;
        }
        let Some(remote_permissions_handle) = remote_handles
            .iter()
            .find(|r| r.guid_prefix == writer_guid_prefix)
            .and_then(|r| r.remote_permissions_handle.as_ref())
        else {
            return true;
        };
        access_control
            .check_remote_topic(
                remote_permissions_handle,
                self.domain_participant.domain_id,
                topic_data,
            )
            .is_ok()
    }

    /// Calls `validate_remote_identity` synchronously and advances the
    /// discovered participant's inline auth state.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn run_validate_remote_identity<
        Auth: Authentication,
        Access: AccessControl,
        Crypto: Cryptographic,
    >(
        &mut self,
        remote_guid: Guid,
        now: Time,
        transport_participant: &mut impl RtpsParticipant,
        auth_plugin: &mut Auth,
        local_identity_handle: &Auth::IdentityHandle,
        access_control_plugin: Option<&mut Access>,
        remote_handles: &mut Vec<RemoteParticipantSecurityHandles<Auth, Access>>,
        crypto_plugin: Option<&mut Crypto>,
        crypto_handles: &mut CryptoHandles<Crypto>,
    ) {
        let (remote_identity_token, remote_auth_request_token) = {
            let Some(p) = self.find_discovered_mut(remote_guid.prefix()) else {
                return;
            };
            (
                p.dds_participant_data
                    .identity_token
                    .clone()
                    .unwrap_or_default(),
                p.auth.remote_auth_request_token.take(),
            )
        };

        let outcome = auth_plugin.validate_remote_identity(
            local_identity_handle,
            remote_identity_token,
            remote_auth_request_token,
            remote_guid,
        );

        match outcome {
            ValidationResult::ValidationOk(out) => {
                remote_handles_mut(remote_handles, remote_guid.prefix()).remote_identity_handle =
                    Some(out.remote_identity_handle);
                self.maybe_send_auth_request_token(
                    remote_guid,
                    out.local_auth_request_token,
                    now,
                    transport_participant,
                );
                self.authorize_remote_participant(
                    remote_guid,
                    now,
                    transport_participant,
                    auth_plugin,
                    local_identity_handle,
                    access_control_plugin,
                    Some(AuthenticatedPeerCredentialToken::default()),
                    remote_handles,
                    crypto_plugin,
                    crypto_handles,
                );
            }
            ValidationResult::ValidationPendingHandshakeRequest(out) => {
                remote_handles_mut(remote_handles, remote_guid.prefix()).remote_identity_handle =
                    Some(out.remote_identity_handle);
                if let Some(p) = self.find_discovered_mut(remote_guid.prefix()) {
                    p.auth.phase = RemoteAuthPhase::PendingBeginHandshakeRequest;
                    p.auth.retry_at = None;
                    p.auth.retry_count = 0;
                }
                self.maybe_send_auth_request_token(
                    remote_guid,
                    out.local_auth_request_token,
                    now,
                    transport_participant,
                );
                self.run_begin_handshake_request(
                    remote_guid,
                    now,
                    transport_participant,
                    auth_plugin,
                    local_identity_handle,
                    access_control_plugin,
                    remote_handles,
                    crypto_plugin,
                    crypto_handles,
                );
            }
            ValidationResult::ValidationPendingHandshakeMessage(out) => {
                remote_handles_mut(remote_handles, remote_guid.prefix()).remote_identity_handle =
                    Some(out.remote_identity_handle);
                if let Some(p) = self.find_discovered_mut(remote_guid.prefix()) {
                    p.auth.phase = RemoteAuthPhase::WaitingForHandshakeRequest;
                    p.auth.retry_at = None;
                }
                self.maybe_send_auth_request_token(
                    remote_guid,
                    out.local_auth_request_token,
                    now,
                    transport_participant,
                );
            }
            ValidationResult::ValidationOkFinalMessage(out) => {
                remote_handles_mut(remote_handles, remote_guid.prefix()).remote_identity_handle =
                    Some(out.remote_identity_handle);
                self.maybe_send_auth_request_token(
                    remote_guid,
                    out.local_auth_request_token,
                    now,
                    transport_participant,
                );
                self.authorize_remote_participant(
                    remote_guid,
                    now,
                    transport_participant,
                    auth_plugin,
                    local_identity_handle,
                    access_control_plugin,
                    Some(AuthenticatedPeerCredentialToken::default()),
                    remote_handles,
                    crypto_plugin,
                    crypto_handles,
                );
            }
            ValidationResult::ValidationPendingRetry => {
                if let Some(p) = self.find_discovered_mut(remote_guid.prefix()) {
                    p.auth.phase = RemoteAuthPhase::PendingValidateRemote;
                    p.auth.retry_at = Some(now + AUTH_RETRY_INTERVAL);
                }
            }
            ValidationResult::ValidationFailed(_) => {
                self.fail_remote_authentication(
                    remote_guid,
                    now,
                    remote_handles,
                    crypto_plugin,
                    crypto_handles,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn run_begin_handshake_request<
        Auth: Authentication,
        Access: AccessControl,
        Crypto: Cryptographic,
    >(
        &mut self,
        remote_guid: Guid,
        now: Time,
        transport_participant: &mut impl RtpsParticipant,
        auth_plugin: &mut Auth,
        local_identity_handle: &Auth::IdentityHandle,
        access_control_plugin: Option<&mut Access>,
        remote_handles: &mut Vec<RemoteParticipantSecurityHandles<Auth, Access>>,
        crypto_plugin: Option<&mut Crypto>,
        crypto_handles: &mut CryptoHandles<Crypto>,
    ) {
        let serialized_local_participant_data = self.serialized_local_participant_data();
        let outcome = {
            let Some(remote_identity_handle) = remote_handles
                .iter()
                .find(|r| r.guid_prefix == remote_guid.prefix())
                .and_then(|r| r.remote_identity_handle.as_ref())
            else {
                return;
            };
            auth_plugin.begin_handshake_request(
                local_identity_handle,
                remote_identity_handle,
                &serialized_local_participant_data,
            )
        };

        match outcome {
            ValidationResult::ValidationPendingHandshakeMessage(out) => {
                remote_handles_mut(remote_handles, remote_guid.prefix()).handshake_handle =
                    Some(out.handshake_handle);
                let sent = self.send_stateless_security_message(
                    remote_guid,
                    MessageIdentity::default(),
                    GMCLASSID_SECURITY_AUTH_HANDSHAKE,
                    out.handshake_message_token.0,
                    now,
                    transport_participant,
                );
                if let Some(p) = self.find_discovered_mut(remote_guid.prefix()) {
                    p.auth.last_sent_message_identity =
                        sent.as_ref().map(|m| m.message_identity.clone());
                    p.auth.last_sent_handshake_message = sent;
                    p.auth.phase = RemoteAuthPhase::WaitingHandshakeReply;
                    p.auth.retry_at = Some(now + AUTH_RETRY_INTERVAL);
                    p.auth.retry_count = 0;
                }
            }
            ValidationResult::ValidationOkFinalMessage(out) => {
                remote_handles_mut(remote_handles, remote_guid.prefix()).handshake_handle =
                    Some(out.handshake_handle);
                let sent = self.send_stateless_security_message(
                    remote_guid,
                    MessageIdentity::default(),
                    GMCLASSID_SECURITY_AUTH_HANDSHAKE,
                    out.handshake_message_token.0,
                    now,
                    transport_participant,
                );
                if let Some(p) = self.find_discovered_mut(remote_guid.prefix()) {
                    p.auth.last_sent_message_identity =
                        sent.as_ref().map(|m| m.message_identity.clone());
                    p.auth.last_sent_handshake_message = sent;
                }
                self.finalize_handshake(
                    remote_guid,
                    now,
                    transport_participant,
                    auth_plugin,
                    local_identity_handle,
                    access_control_plugin,
                    remote_handles,
                    crypto_plugin,
                    crypto_handles,
                );
            }
            ValidationResult::ValidationOk(out) => {
                remote_handles_mut(remote_handles, remote_guid.prefix()).handshake_handle =
                    Some(out.handshake_handle);
                self.finalize_handshake(
                    remote_guid,
                    now,
                    transport_participant,
                    auth_plugin,
                    local_identity_handle,
                    access_control_plugin,
                    remote_handles,
                    crypto_plugin,
                    crypto_handles,
                );
            }
            ValidationResult::ValidationPendingRetry => {
                if let Some(p) = self.find_discovered_mut(remote_guid.prefix()) {
                    p.auth.phase = RemoteAuthPhase::PendingBeginHandshakeRequest;
                    p.auth.retry_at = Some(now + AUTH_RETRY_INTERVAL);
                }
            }
            ValidationResult::ValidationPendingHandshakeRequest(_)
            | ValidationResult::ValidationFailed(_) => {
                self.fail_remote_authentication(
                    remote_guid,
                    now,
                    remote_handles,
                    crypto_plugin,
                    crypto_handles,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn run_begin_handshake_reply<
        Auth: Authentication,
        Access: AccessControl,
        Crypto: Cryptographic,
    >(
        &mut self,
        remote_guid: Guid,
        token: HandshakeMessageToken,
        related_message_identity: MessageIdentity,
        now: Time,
        transport_participant: &mut impl RtpsParticipant,
        auth_plugin: &mut Auth,
        local_identity_handle: &Auth::IdentityHandle,
        access_control_plugin: Option<&mut Access>,
        remote_handles: &mut Vec<RemoteParticipantSecurityHandles<Auth, Access>>,
        crypto_plugin: Option<&mut Crypto>,
        crypto_handles: &mut CryptoHandles<Crypto>,
    ) {
        let serialized_local_participant_data = self.serialized_local_participant_data();
        let outcome = {
            let Some(remote_identity_handle) = remote_handles
                .iter()
                .find(|r| r.guid_prefix == remote_guid.prefix())
                .and_then(|r| r.remote_identity_handle.as_ref())
            else {
                return;
            };
            auth_plugin.begin_handshake_reply(
                token.clone(),
                remote_identity_handle,
                local_identity_handle,
                &serialized_local_participant_data,
            )
        };

        match outcome {
            ValidationResult::ValidationPendingHandshakeMessage(out) => {
                remote_handles_mut(remote_handles, remote_guid.prefix()).handshake_handle =
                    Some(out.handshake_handle);
                let sent = self.send_stateless_security_message(
                    remote_guid,
                    related_message_identity,
                    GMCLASSID_SECURITY_AUTH_HANDSHAKE,
                    out.handshake_message_out.0,
                    now,
                    transport_participant,
                );
                if let Some(p) = self.find_discovered_mut(remote_guid.prefix()) {
                    p.auth.last_sent_message_identity =
                        sent.as_ref().map(|m| m.message_identity.clone());
                    p.auth.last_sent_handshake_message = sent;
                    p.auth.phase = RemoteAuthPhase::HandshakeInProgress;
                    p.auth.retry_at = Some(now + AUTH_RETRY_INTERVAL);
                    p.auth.retry_count = 0;
                }
            }
            ValidationResult::ValidationOkFinalMessage(out) => {
                remote_handles_mut(remote_handles, remote_guid.prefix()).handshake_handle =
                    Some(out.handshake_handle);
                let sent = self.send_stateless_security_message(
                    remote_guid,
                    related_message_identity,
                    GMCLASSID_SECURITY_AUTH_HANDSHAKE,
                    out.handshake_message_out.0,
                    now,
                    transport_participant,
                );
                if let Some(p) = self.find_discovered_mut(remote_guid.prefix()) {
                    p.auth.last_sent_message_identity =
                        sent.as_ref().map(|m| m.message_identity.clone());
                    p.auth.last_sent_handshake_message = sent;
                }
                self.finalize_handshake(
                    remote_guid,
                    now,
                    transport_participant,
                    auth_plugin,
                    local_identity_handle,
                    access_control_plugin,
                    remote_handles,
                    crypto_plugin,
                    crypto_handles,
                );
            }
            ValidationResult::ValidationOk(out) => {
                remote_handles_mut(remote_handles, remote_guid.prefix()).handshake_handle =
                    Some(out.handshake_handle);
                self.finalize_handshake(
                    remote_guid,
                    now,
                    transport_participant,
                    auth_plugin,
                    local_identity_handle,
                    access_control_plugin,
                    remote_handles,
                    crypto_plugin,
                    crypto_handles,
                );
            }
            ValidationResult::ValidationPendingRetry => {
                if let Some(p) = self.find_discovered_mut(remote_guid.prefix()) {
                    p.auth.phase = RemoteAuthPhase::PendingBeginHandshakeReply {
                        token,
                        related_message_identity,
                    };
                    p.auth.retry_at = Some(now + AUTH_RETRY_INTERVAL);
                }
            }
            ValidationResult::ValidationPendingHandshakeRequest(_)
            | ValidationResult::ValidationFailed(_) => {
                self.fail_remote_authentication(
                    remote_guid,
                    now,
                    remote_handles,
                    crypto_plugin,
                    crypto_handles,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn run_process_handshake<Auth: Authentication, Access: AccessControl, Crypto: Cryptographic>(
        &mut self,
        remote_guid: Guid,
        token: HandshakeMessageToken,
        related_message_identity: MessageIdentity,
        now: Time,
        transport_participant: &mut impl RtpsParticipant,
        auth_plugin: &mut Auth,
        local_identity_handle: &Auth::IdentityHandle,
        access_control_plugin: Option<&mut Access>,
        remote_handles: &mut Vec<RemoteParticipantSecurityHandles<Auth, Access>>,
        crypto_plugin: Option<&mut Crypto>,
        crypto_handles: &mut CryptoHandles<Crypto>,
    ) {
        let outcome = {
            let Some(handshake_handle) = remote_handles
                .iter()
                .find(|r| r.guid_prefix == remote_guid.prefix())
                .and_then(|r| r.handshake_handle.as_ref())
            else {
                return;
            };
            auth_plugin.process_handshake(token.clone(), handshake_handle)
        };

        match outcome {
            ValidationResult::ValidationPendingHandshakeMessage(Some(out_token)) => {
                let sent = self.send_stateless_security_message(
                    remote_guid,
                    related_message_identity,
                    GMCLASSID_SECURITY_AUTH_HANDSHAKE,
                    out_token.0,
                    now,
                    transport_participant,
                );
                if let Some(p) = self.find_discovered_mut(remote_guid.prefix()) {
                    p.auth.last_sent_message_identity =
                        sent.as_ref().map(|m| m.message_identity.clone());
                    p.auth.last_sent_handshake_message = sent;
                    p.auth.phase = RemoteAuthPhase::HandshakeInProgress;
                    p.auth.retry_at = Some(now + AUTH_RETRY_INTERVAL);
                    p.auth.retry_count = 0;
                }
            }
            ValidationResult::ValidationOkFinalMessage(Some(out_token)) => {
                let sent = self.send_stateless_security_message(
                    remote_guid,
                    related_message_identity,
                    GMCLASSID_SECURITY_AUTH_HANDSHAKE,
                    out_token.0,
                    now,
                    transport_participant,
                );
                if let Some(p) = self.find_discovered_mut(remote_guid.prefix()) {
                    p.auth.last_sent_message_identity =
                        sent.as_ref().map(|m| m.message_identity.clone());
                    p.auth.last_sent_handshake_message = sent;
                }
                self.finalize_handshake(
                    remote_guid,
                    now,
                    transport_participant,
                    auth_plugin,
                    local_identity_handle,
                    access_control_plugin,
                    remote_handles,
                    crypto_plugin,
                    crypto_handles,
                );
            }
            ValidationResult::ValidationOk(_)
            | ValidationResult::ValidationOkFinalMessage(None) => {
                if let Some(p) = self.find_discovered_mut(remote_guid.prefix()) {
                    p.auth.last_sent_handshake_message = None;
                    p.auth.last_sent_message_identity = None;
                }
                self.finalize_handshake(
                    remote_guid,
                    now,
                    transport_participant,
                    auth_plugin,
                    local_identity_handle,
                    access_control_plugin,
                    remote_handles,
                    crypto_plugin,
                    crypto_handles,
                );
            }
            ValidationResult::ValidationPendingRetry => {
                if let Some(p) = self.find_discovered_mut(remote_guid.prefix()) {
                    p.auth.phase = RemoteAuthPhase::PendingProcessHandshake {
                        token,
                        related_message_identity,
                    };
                    p.auth.retry_at = Some(now + AUTH_RETRY_INTERVAL);
                }
            }
            ValidationResult::ValidationPendingHandshakeMessage(None)
            | ValidationResult::ValidationPendingHandshakeRequest(_)
            | ValidationResult::ValidationFailed(_) => {
                self.fail_remote_authentication(
                    remote_guid,
                    now,
                    remote_handles,
                    crypto_plugin,
                    crypto_handles,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn finalize_handshake<Auth: Authentication, Access: AccessControl, Crypto: Cryptographic>(
        &mut self,
        remote_guid: Guid,
        now: Time,
        transport_participant: &mut impl RtpsParticipant,
        auth_plugin: &mut Auth,
        local_identity_handle: &Auth::IdentityHandle,
        access_control_plugin: Option<&mut Access>,
        remote_handles: &mut Vec<RemoteParticipantSecurityHandles<Auth, Access>>,
        crypto_plugin: Option<&mut Crypto>,
        crypto_handles: &mut CryptoHandles<Crypto>,
    ) {
        let (shared_secret_result, peer_credential_result) = {
            let Some(handshake_handle) = remote_handles
                .iter()
                .find(|r| r.guid_prefix == remote_guid.prefix())
                .and_then(|r| r.handshake_handle.as_ref())
            else {
                self.fail_remote_authentication(
                    remote_guid,
                    now,
                    remote_handles,
                    crypto_plugin,
                    crypto_handles,
                );
                return;
            };
            let secret = auth_plugin.get_shared_secret(handshake_handle);
            let cred = if secret.is_ok() {
                Some(auth_plugin.get_authenticated_peer_credential_token(handshake_handle))
            } else {
                None
            };
            (secret, cred)
        };

        let Ok(shared_secret) = shared_secret_result else {
            self.fail_remote_authentication(
                remote_guid,
                now,
                remote_handles,
                crypto_plugin,
                crypto_handles,
            );
            return;
        };
        remote_handles_mut(remote_handles, remote_guid.prefix()).shared_secret_handle =
            Some(shared_secret);

        let peer_credential = match peer_credential_result {
            Some(Ok(cred)) => {
                if let Some(p) = self.find_discovered_mut(remote_guid.prefix()) {
                    p.auth.authenticated_peer_credential_token = Some(cred.clone());
                }
                Some(cred)
            }
            _ => None,
        };

        self.authorize_remote_participant(
            remote_guid,
            now,
            transport_participant,
            auth_plugin,
            local_identity_handle,
            access_control_plugin,
            peer_credential,
            remote_handles,
            crypto_plugin,
            crypto_handles,
        );
    }

    /// Handles an incoming `ParticipantStatelessMessage` synchronously using
    /// the participant-owned authentication plugin and handles, discarding
    /// unexpected messages.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn handle_stateless_security_message<
        Auth: Authentication,
        Access: AccessControl,
        Crypto: Cryptographic,
    >(
        &mut self,
        msg: &ParticipantGenericMessage,
        now: Time,
        transport_participant: &mut impl RtpsParticipant,
        auth_plugin: Option<&mut Auth>,
        local_identity_handle: Option<&Auth::IdentityHandle>,
        access_control_plugin: Option<&mut Access>,
        remote_handles: &mut Vec<RemoteParticipantSecurityHandles<Auth, Access>>,
        crypto_plugin: Option<&mut Crypto>,
        crypto_handles: &mut CryptoHandles<Crypto>,
    ) {
        let (Some(auth_plugin), Some(local_identity_handle)) = (auth_plugin, local_identity_handle)
        else {
            return;
        };
        if self.security_info.is_none() {
            return;
        }
        let local_guid = self.local_participant_guid();
        if msg.destination_participant_guid != GUID_UNKNOWN
            && msg.destination_participant_guid != local_guid
        {
            return;
        }
        let source_guid = msg.message_identity.source_guid;
        if source_guid.prefix() == local_guid.prefix() {
            return;
        }
        let Some(token) = msg.message_data.first().cloned() else {
            return;
        };

        match msg.message_class_id.as_str() {
            GMCLASSID_SECURITY_AUTH_REQUEST => {
                let auth_req = AuthRequestMessageToken(token);
                let phase = self.find_discovered_mut(source_guid.prefix()).map(|p| {
                    let phase = p.auth.phase.clone();
                    if matches!(
                        phase,
                        RemoteAuthPhase::Unvalidated | RemoteAuthPhase::PendingValidateRemote
                    ) {
                        p.auth.remote_auth_request_token = Some(auth_req.clone());
                    }
                    phase
                });
                match phase {
                    None => {
                        if let Some(sec) = &mut self.security_info {
                            sec.pending_auth_requests
                                .retain(|(prefix, _)| *prefix != source_guid.prefix());
                            sec.pending_auth_requests
                                .push((source_guid.prefix(), auth_req));
                        }
                    }
                    Some(RemoteAuthPhase::PendingValidateRemote) => {
                        self.run_validate_remote_identity(
                            source_guid,
                            now,
                            transport_participant,
                            auth_plugin,
                            local_identity_handle,
                            access_control_plugin,
                            remote_handles,
                            crypto_plugin,
                            crypto_handles,
                        );
                    }
                    _ => {}
                }
            }
            GMCLASSID_SECURITY_AUTH_HANDSHAKE => {
                enum HandshakeAction {
                    Ignore,
                    Resend(ParticipantGenericMessage),
                    BeginReply { remote_guid: Guid },
                    Process { remote_guid: Guid },
                }

                let action = {
                    let Some(p) = self.find_discovered_mut(source_guid.prefix()) else {
                        return;
                    };
                    let remote_guid = Guid::from(p.dds_participant_data.key.value);
                    if p.auth
                        .last_received_handshake_seq
                        .is_some_and(|last| msg.message_identity.sequence_number <= last)
                    {
                        match p.auth.last_sent_handshake_message.clone() {
                            Some(last_msg) if p.auth.phase != RemoteAuthPhase::Authenticated => {
                                HandshakeAction::Resend(last_msg)
                            }
                            _ => HandshakeAction::Ignore,
                        }
                    } else {
                        match p.auth.phase {
                            RemoteAuthPhase::WaitingForHandshakeRequest => {
                                p.auth.last_received_handshake_seq =
                                    Some(msg.message_identity.sequence_number);
                                HandshakeAction::BeginReply { remote_guid }
                            }
                            RemoteAuthPhase::WaitingHandshakeReply
                            | RemoteAuthPhase::HandshakeInProgress => {
                                if p.auth.last_sent_message_identity.as_ref().is_some_and(
                                    |expected| expected != &msg.related_message_identity,
                                ) {
                                    HandshakeAction::Ignore
                                } else {
                                    p.auth.last_received_handshake_seq =
                                        Some(msg.message_identity.sequence_number);
                                    HandshakeAction::Process { remote_guid }
                                }
                            }
                            _ => HandshakeAction::Ignore,
                        }
                    }
                };

                match action {
                    HandshakeAction::Ignore => {}
                    HandshakeAction::Resend(last_msg) => {
                        self.write_stateless_message(&last_msg, now, transport_participant);
                    }
                    HandshakeAction::BeginReply { remote_guid } => {
                        self.run_begin_handshake_reply(
                            remote_guid,
                            HandshakeMessageToken(token),
                            msg.message_identity.clone(),
                            now,
                            transport_participant,
                            auth_plugin,
                            local_identity_handle,
                            access_control_plugin,
                            remote_handles,
                            crypto_plugin,
                            crypto_handles,
                        );
                    }
                    HandshakeAction::Process { remote_guid } => {
                        self.run_process_handshake(
                            remote_guid,
                            HandshakeMessageToken(token),
                            msg.message_identity.clone(),
                            now,
                            transport_participant,
                            auth_plugin,
                            local_identity_handle,
                            access_control_plugin,
                            remote_handles,
                            crypto_plugin,
                            crypto_handles,
                        );
                    }
                }
            }
            _ => {}
        }
    }

    /// Processes any due authentication retries or handshake message resends.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn handle_security_retry<
        Auth: Authentication,
        Access: AccessControl,
        Crypto: Cryptographic,
    >(
        &mut self,
        now: Time,
        transport_participant: &mut impl RtpsParticipant,
        auth_plugin: Option<&mut Auth>,
        local_identity_handle: Option<&Auth::IdentityHandle>,
        mut access_control_plugin: Option<&mut Access>,
        remote_handles: &mut Vec<RemoteParticipantSecurityHandles<Auth, Access>>,
        mut crypto_plugin: Option<&mut Crypto>,
        crypto_handles: &mut CryptoHandles<Crypto>,
    ) {
        let (Some(auth_plugin), Some(local_identity_handle)) = (auth_plugin, local_identity_handle)
        else {
            return;
        };

        enum RetryAction {
            Fail(Guid),
            ValidateRemote(Guid),
            BeginHandshakeRequest(Guid),
            BeginHandshakeReply(Guid, HandshakeMessageToken, MessageIdentity),
            ProcessHandshake(Guid, HandshakeMessageToken, MessageIdentity),
            Resend(ParticipantGenericMessage),
        }

        let mut actions = Vec::new();
        for p in &mut self.domain_participant.discovered_participant_list {
            let Some(retry_at) = p.auth.retry_at else {
                continue;
            };
            if retry_at > now {
                continue;
            }
            let remote_guid = Guid::from(p.dds_participant_data.key.value);
            if p.auth.retry_count >= MAX_AUTH_RETRIES {
                p.auth.retry_at = None;
                actions.push(RetryAction::Fail(remote_guid));
                continue;
            }
            p.auth.retry_count += 1;
            match p.auth.phase.clone() {
                RemoteAuthPhase::PendingValidateRemote => {
                    actions.push(RetryAction::ValidateRemote(remote_guid));
                }
                RemoteAuthPhase::PendingBeginHandshakeRequest => {
                    actions.push(RetryAction::BeginHandshakeRequest(remote_guid));
                }
                RemoteAuthPhase::PendingBeginHandshakeReply {
                    token,
                    related_message_identity,
                } => {
                    actions.push(RetryAction::BeginHandshakeReply(
                        remote_guid,
                        token,
                        related_message_identity,
                    ));
                }
                RemoteAuthPhase::PendingProcessHandshake {
                    token,
                    related_message_identity,
                } => {
                    actions.push(RetryAction::ProcessHandshake(
                        remote_guid,
                        token,
                        related_message_identity,
                    ));
                }
                RemoteAuthPhase::WaitingHandshakeReply | RemoteAuthPhase::HandshakeInProgress => {
                    if let Some(last_msg) = p.auth.last_sent_handshake_message.clone() {
                        p.auth.retry_at = Some(now + AUTH_RETRY_INTERVAL);
                        actions.push(RetryAction::Resend(last_msg));
                    } else {
                        p.auth.retry_at = None;
                    }
                }
                _ => {
                    p.auth.retry_at = None;
                }
            }
        }

        for action in actions {
            match action {
                RetryAction::Fail(remote_guid) => {
                    self.fail_remote_authentication(
                        remote_guid,
                        now,
                        remote_handles,
                        crypto_plugin.as_deref_mut(),
                        crypto_handles,
                    );
                }
                RetryAction::ValidateRemote(remote_guid) => {
                    self.run_validate_remote_identity(
                        remote_guid,
                        now,
                        transport_participant,
                        auth_plugin,
                        local_identity_handle,
                        access_control_plugin.as_deref_mut(),
                        remote_handles,
                        crypto_plugin.as_deref_mut(),
                        crypto_handles,
                    );
                }
                RetryAction::BeginHandshakeRequest(remote_guid) => {
                    self.run_begin_handshake_request(
                        remote_guid,
                        now,
                        transport_participant,
                        auth_plugin,
                        local_identity_handle,
                        access_control_plugin.as_deref_mut(),
                        remote_handles,
                        crypto_plugin.as_deref_mut(),
                        crypto_handles,
                    );
                }
                RetryAction::BeginHandshakeReply(remote_guid, token, related_id) => {
                    self.run_begin_handshake_reply(
                        remote_guid,
                        token,
                        related_id,
                        now,
                        transport_participant,
                        auth_plugin,
                        local_identity_handle,
                        access_control_plugin.as_deref_mut(),
                        remote_handles,
                        crypto_plugin.as_deref_mut(),
                        crypto_handles,
                    );
                }
                RetryAction::ProcessHandshake(remote_guid, token, related_id) => {
                    self.run_process_handshake(
                        remote_guid,
                        token,
                        related_id,
                        now,
                        transport_participant,
                        auth_plugin,
                        local_identity_handle,
                        access_control_plugin.as_deref_mut(),
                        remote_handles,
                        crypto_plugin.as_deref_mut(),
                        crypto_handles,
                    );
                }
                RetryAction::Resend(last_msg) => {
                    self.write_stateless_message(&last_msg, now, transport_participant);
                }
            }
        }
    }
}
