use dust_dds::{
    builtin_topics::{
        ParticipantBuiltinTopicData, PublicationBuiltinTopicData, SubscriptionBuiltinTopicData,
        TopicBuiltinTopicData,
    },
    infrastructure::{
        domain::DomainId,
        instance::InstanceHandle,
        qos::{DataReaderQos, DataWriterQos, DomainParticipantQos, TopicQos},
        qos_policy::{DataTagQosPolicy, PartitionQosPolicy},
    },
    security::{
        plugins::{
            access_control::{AccessControl, CheckRemoteDataReaderOut},
            access_control_listener::AccessControlListener,
            authentication::{
                Authentication, BeginHandshakeReplyOut, BeginHandshakeRequestOut,
                ValidateLocalIdentityOut, ValidateRemoteIdentityOut, ValidationResult,
            },
            authentication_listener::AuthenticationListener,
            types::SecurityException,
        },
        types::{
            AuthRequestMessageToken, AuthenticatedPeerCredentialToken, EndpointSecurityConfig,
            HandshakeMessageToken, IdentityStatusToken, IdentityToken,
            ParticipantSecurityAlgorithmInfo, ParticipantSecurityConfig,
            PermissionsCredentialToken, PermissionsToken, TopicSecurityConfig,
        },
    },
    transport::types::Guid,
};

#[derive(Default)]
pub struct StubAuthentication {
    pub validate_local_identity_fn: Option<
        Box<
            dyn FnMut(
                    DomainId,
                    &DomainParticipantQos,
                    Guid,
                ) -> ValidationResult<ValidateLocalIdentityOut<u32>>
                + Send,
        >,
    >,
    pub validate_remote_identity_fn: Option<
        Box<
            dyn FnMut(
                    &u32,
                    IdentityToken,
                    Option<AuthRequestMessageToken>,
                    Guid,
                ) -> ValidationResult<ValidateRemoteIdentityOut<u32>>
                + Send,
        >,
    >,
    pub begin_handshake_request_fn: Option<
        Box<dyn FnMut(&u32, &u32, &[u8]) -> ValidationResult<BeginHandshakeRequestOut<u64>> + Send>,
    >,
    pub begin_handshake_reply_fn: Option<
        Box<
            dyn FnMut(
                    HandshakeMessageToken,
                    &u32,
                    &u32,
                    &[u8],
                ) -> ValidationResult<BeginHandshakeReplyOut<u64>>
                + Send,
        >,
    >,
    pub process_handshake_fn: Option<
        Box<
            dyn FnMut(
                    HandshakeMessageToken,
                    &u64,
                ) -> ValidationResult<Option<HandshakeMessageToken>>
                + Send,
        >,
    >,
    pub get_shared_secret_fn:
        Option<Box<dyn FnMut(&u64) -> Result<u128, SecurityException> + Send>>,
    pub get_authenticated_peer_credential_token_fn: Option<
        Box<dyn FnMut(&u64) -> Result<AuthenticatedPeerCredentialToken, SecurityException> + Send>,
    >,
    pub get_identity_token_fn:
        Option<Box<dyn FnMut(&u32) -> Result<IdentityToken, SecurityException> + Send>>,
    pub get_identity_status_token_fn: Option<
        Box<dyn FnMut(&u32) -> Result<Option<IdentityStatusToken>, SecurityException> + Send>,
    >,
    pub set_participant_security_config_fn: Option<
        Box<
            dyn FnMut(
                    &u32,
                    &ParticipantSecurityConfig,
                )
                    -> Result<ParticipantSecurityAlgorithmInfo, SecurityException>
                + Send,
        >,
    >,
}

impl Authentication for StubAuthentication {
    type IdentityHandle = u32;
    type HandshakeHandle = u64;
    type SharedSecretHandle = u128;

    fn validate_local_identity(
        &mut self,
        domain_id: DomainId,
        participant_qos: &DomainParticipantQos,
        candidate_participant_guid: Guid,
    ) -> ValidationResult<ValidateLocalIdentityOut<Self::IdentityHandle>> {
        if let Some(ref mut f) = self.validate_local_identity_fn {
            f(domain_id, participant_qos, candidate_participant_guid)
        } else {
            ValidationResult::ValidationOk(ValidateLocalIdentityOut {
                local_identity_handle: 1,
                adjusted_participant_guid: candidate_participant_guid,
            })
        }
    }

    fn validate_remote_identity(
        &mut self,
        local_identity_handle: &Self::IdentityHandle,
        remote_identity_token: IdentityToken,
        remote_auth_request_token: Option<AuthRequestMessageToken>,
        remote_participant_guid: Guid,
    ) -> ValidationResult<ValidateRemoteIdentityOut<Self::IdentityHandle>> {
        if let Some(ref mut f) = self.validate_remote_identity_fn {
            f(
                local_identity_handle,
                remote_identity_token,
                remote_auth_request_token,
                remote_participant_guid,
            )
        } else {
            ValidationResult::ValidationOk(ValidateRemoteIdentityOut {
                remote_identity_handle: 1,
                local_auth_request_token: AuthRequestMessageToken::default(),
            })
        }
    }

    fn begin_handshake_request(
        &mut self,
        initiator_identity_handle: &Self::IdentityHandle,
        replier_identity_handle: &Self::IdentityHandle,
        serialized_local_participant_data: &[u8],
    ) -> ValidationResult<BeginHandshakeRequestOut<Self::HandshakeHandle>> {
        if let Some(ref mut f) = self.begin_handshake_request_fn {
            f(
                initiator_identity_handle,
                replier_identity_handle,
                serialized_local_participant_data,
            )
        } else {
            ValidationResult::ValidationPendingHandshakeMessage(BeginHandshakeRequestOut {
                handshake_handle: 1,
                handshake_message_token: HandshakeMessageToken::default(),
            })
        }
    }

    fn begin_handshake_reply(
        &mut self,
        handshake_message_in: HandshakeMessageToken,
        initiator_identity_handle: &Self::IdentityHandle,
        replier_identity_handle: &Self::IdentityHandle,
        serialized_local_participant_data: &[u8],
    ) -> ValidationResult<BeginHandshakeReplyOut<Self::HandshakeHandle>> {
        if let Some(ref mut f) = self.begin_handshake_reply_fn {
            f(
                handshake_message_in,
                initiator_identity_handle,
                replier_identity_handle,
                serialized_local_participant_data,
            )
        } else {
            ValidationResult::ValidationPendingHandshakeMessage(BeginHandshakeReplyOut {
                handshake_handle: 1,
                handshake_message_out: HandshakeMessageToken::default(),
            })
        }
    }

    fn process_handshake(
        &mut self,
        handshake_message_in: HandshakeMessageToken,
        handshake_handle: &Self::HandshakeHandle,
    ) -> ValidationResult<Option<HandshakeMessageToken>> {
        if let Some(ref mut f) = self.process_handshake_fn {
            f(handshake_message_in, handshake_handle)
        } else {
            ValidationResult::ValidationOk(None)
        }
    }

    fn get_shared_secret(
        &mut self,
        handshake_handle: &Self::HandshakeHandle,
    ) -> Result<Self::SharedSecretHandle, SecurityException> {
        if let Some(ref mut f) = self.get_shared_secret_fn {
            f(handshake_handle)
        } else {
            Ok(1)
        }
    }

    fn get_authenticated_peer_credential_token(
        &mut self,
        handshake_handle: &Self::HandshakeHandle,
    ) -> Result<AuthenticatedPeerCredentialToken, SecurityException> {
        if let Some(ref mut f) = self.get_authenticated_peer_credential_token_fn {
            f(handshake_handle)
        } else {
            Ok(AuthenticatedPeerCredentialToken::default())
        }
    }

    fn get_identity_token(
        &mut self,
        handle: &Self::IdentityHandle,
    ) -> Result<IdentityToken, SecurityException> {
        if let Some(ref mut f) = self.get_identity_token_fn {
            f(handle)
        } else {
            Ok(IdentityToken::default())
        }
    }

    fn get_identity_status_token(
        &mut self,
        handle: &Self::IdentityHandle,
    ) -> Result<Option<IdentityStatusToken>, SecurityException> {
        if let Some(ref mut f) = self.get_identity_status_token_fn {
            f(handle)
        } else {
            Ok(Some(IdentityStatusToken::default()))
        }
    }

    fn set_participant_security_config(
        &mut self,
        handle: &Self::IdentityHandle,
        participant_security_config: &ParticipantSecurityConfig,
    ) -> Result<ParticipantSecurityAlgorithmInfo, SecurityException> {
        if let Some(ref mut f) = self.set_participant_security_config_fn {
            f(handle, participant_security_config)
        } else {
            Ok(participant_security_config.algorithm_info)
        }
    }

    fn set_permissions_credential_and_token(
        &mut self,
        _handle: &Self::IdentityHandle,
        _permissions_credential_token: PermissionsCredentialToken,
    ) -> Result<(), SecurityException> {
        Ok(())
    }

    fn set_listener<L>(&mut self, _listener: Option<L>) -> Result<(), SecurityException>
    where
        L: AuthenticationListener<IdentityHandle = Self::IdentityHandle>,
    {
        Ok(())
    }

    fn return_identity_token(&mut self, _token: IdentityToken) -> Result<(), SecurityException> {
        Ok(())
    }

    fn return_identity_status_token(
        &mut self,
        _token: IdentityStatusToken,
    ) -> Result<(), SecurityException> {
        Ok(())
    }

    fn return_authenticated_peer_credential_token(
        &mut self,
        _peer_credential_token: AuthenticatedPeerCredentialToken,
    ) -> Result<(), SecurityException> {
        Ok(())
    }

    fn return_handshake_handle(
        &mut self,
        _handshake_handle: Self::HandshakeHandle,
    ) -> Result<(), SecurityException> {
        Ok(())
    }

    fn return_identity_handle(
        &mut self,
        _identity_handle: Self::IdentityHandle,
    ) -> Result<(), SecurityException> {
        Ok(())
    }

    fn return_sharedsecret_handle(
        &mut self,
        _sharedsecret_handle: Self::SharedSecretHandle,
    ) -> Result<(), SecurityException> {
        Ok(())
    }
}

#[derive(Default)]
pub struct StubAccessControl {
    pub validate_local_permissions_fn: Option<
        Box<dyn FnMut(DomainId, &DomainParticipantQos) -> Result<u32, SecurityException> + Send>,
    >,
    pub check_create_participant_fn: Option<
        Box<
            dyn FnMut(&u32, DomainId, &DomainParticipantQos) -> Result<(), SecurityException>
                + Send,
        >,
    >,
    pub get_permissions_token_fn:
        Option<Box<dyn FnMut(&u32) -> Result<PermissionsToken, SecurityException> + Send>>,
    pub get_participant_security_config_fn:
        Option<Box<dyn FnMut(&u32) -> Result<ParticipantSecurityConfig, SecurityException> + Send>>,
    pub check_create_datawriter_fn: Option<
        Box<
            dyn FnMut(
                    &u32,
                    DomainId,
                    &str,
                    &DataWriterQos,
                    &PartitionQosPolicy,
                    &DataTagQosPolicy,
                ) -> Result<(), SecurityException>
                + Send,
        >,
    >,
    pub check_create_datareader_fn: Option<
        Box<
            dyn FnMut(
                    &u32,
                    DomainId,
                    &str,
                    &DataReaderQos,
                    &PartitionQosPolicy,
                    &DataTagQosPolicy,
                ) -> Result<(), SecurityException>
                + Send,
        >,
    >,
    pub check_create_topic_fn: Option<
        Box<dyn FnMut(&u32, DomainId, &str, &TopicQos) -> Result<(), SecurityException> + Send>,
    >,
    pub get_topic_security_config_fn:
        Option<Box<dyn FnMut(&u32, &str) -> Result<TopicSecurityConfig, SecurityException> + Send>>,
    pub get_datawriter_security_config_fn: Option<
        Box<
            dyn FnMut(
                    &u32,
                    &str,
                    &PartitionQosPolicy,
                    &DataTagQosPolicy,
                ) -> Result<EndpointSecurityConfig, SecurityException>
                + Send,
        >,
    >,
    pub get_datareader_security_config_fn: Option<
        Box<
            dyn FnMut(
                    &u32,
                    &str,
                    &PartitionQosPolicy,
                    &DataTagQosPolicy,
                ) -> Result<EndpointSecurityConfig, SecurityException>
                + Send,
        >,
    >,
    pub validate_remote_permissions_fn: Option<
        Box<
            dyn FnMut(
                    PermissionsToken,
                    AuthenticatedPeerCredentialToken,
                ) -> Result<u32, SecurityException>
                + Send,
        >,
    >,
    pub check_remote_participant_fn: Option<
        Box<
            dyn FnMut(&u32, DomainId, &ParticipantBuiltinTopicData) -> Result<(), SecurityException>
                + Send,
        >,
    >,
    pub check_remote_topic_fn: Option<
        Box<
            dyn FnMut(&u32, DomainId, &TopicBuiltinTopicData) -> Result<(), SecurityException>
                + Send,
        >,
    >,
    pub check_remote_datawriter_fn: Option<
        Box<
            dyn FnMut(&u32, DomainId, &PublicationBuiltinTopicData) -> Result<(), SecurityException>
                + Send,
        >,
    >,
    pub check_remote_datareader_fn: Option<
        Box<
            dyn FnMut(
                    &u32,
                    DomainId,
                    &SubscriptionBuiltinTopicData,
                ) -> Result<CheckRemoteDataReaderOut, SecurityException>
                + Send,
        >,
    >,
    pub check_local_datawriter_match_fn: Option<
        Box<
            dyn FnMut(
                    &u32,
                    &u32,
                    &PublicationBuiltinTopicData,
                    &SubscriptionBuiltinTopicData,
                ) -> Result<(), SecurityException>
                + Send,
        >,
    >,
    pub check_local_datareader_match_fn: Option<
        Box<
            dyn FnMut(
                    &u32,
                    &u32,
                    &SubscriptionBuiltinTopicData,
                    &PublicationBuiltinTopicData,
                ) -> Result<(), SecurityException>
                + Send,
        >,
    >,
    pub check_remote_datawriter_register_instance_fn: Option<
        Box<
            dyn FnMut(
                    &u32,
                    &SubscriptionBuiltinTopicData,
                    &InstanceHandle,
                    &InstanceHandle,
                ) -> Result<(), SecurityException>
                + Send,
        >,
    >,
    pub check_remote_datawriter_dispose_instance_fn: Option<
        Box<
            dyn FnMut(
                    &u32,
                    &SubscriptionBuiltinTopicData,
                    &InstanceHandle,
                    &InstanceHandle,
                ) -> Result<(), SecurityException>
                + Send,
        >,
    >,
}

impl AccessControl for StubAccessControl {
    type PermissionsHandle = u32;

    fn validate_local_permissions<A>(
        &mut self,
        _auth_plugin: &mut A,
        _identity: &A::IdentityHandle,
        domain_id: DomainId,
        participant_qos: &DomainParticipantQos,
    ) -> Result<Self::PermissionsHandle, SecurityException>
    where
        A: Authentication,
    {
        if let Some(ref mut f) = self.validate_local_permissions_fn {
            f(domain_id, participant_qos)
        } else {
            Ok(1)
        }
    }

    fn validate_remote_permissions<A>(
        &mut self,
        _auth_plugin: &mut A,
        _local_identity_handle: &A::IdentityHandle,
        _remote_identity_handle: &A::IdentityHandle,
        remote_permissions_token: PermissionsToken,
        remote_credential_token: AuthenticatedPeerCredentialToken,
    ) -> Result<Self::PermissionsHandle, SecurityException>
    where
        A: Authentication,
    {
        if let Some(ref mut f) = self.validate_remote_permissions_fn {
            f(remote_permissions_token, remote_credential_token)
        } else {
            Ok(1)
        }
    }

    fn check_create_participant(
        &mut self,
        permissions_handle: &Self::PermissionsHandle,
        domain_id: DomainId,
        qos: &DomainParticipantQos,
    ) -> Result<(), SecurityException> {
        if let Some(ref mut f) = self.check_create_participant_fn {
            f(permissions_handle, domain_id, qos)
        } else {
            Ok(())
        }
    }

    fn check_create_datawriter(
        &mut self,
        permissions_handle: &Self::PermissionsHandle,
        domain_id: DomainId,
        topic_name: &str,
        qos: &DataWriterQos,
        partition: &PartitionQosPolicy,
        data_tag: &DataTagQosPolicy,
    ) -> Result<(), SecurityException> {
        if let Some(ref mut f) = self.check_create_datawriter_fn {
            f(
                permissions_handle,
                domain_id,
                topic_name,
                qos,
                partition,
                data_tag,
            )
        } else {
            Ok(())
        }
    }

    fn check_create_datareader(
        &mut self,
        permissions_handle: &Self::PermissionsHandle,
        domain_id: DomainId,
        topic_name: &str,
        qos: &DataReaderQos,
        partition: &PartitionQosPolicy,
        data_tag: &DataTagQosPolicy,
    ) -> Result<(), SecurityException> {
        if let Some(ref mut f) = self.check_create_datareader_fn {
            f(
                permissions_handle,
                domain_id,
                topic_name,
                qos,
                partition,
                data_tag,
            )
        } else {
            Ok(())
        }
    }

    fn check_create_topic(
        &mut self,
        permissions_handle: &Self::PermissionsHandle,
        domain_id: DomainId,
        topic_name: &str,
        qos: &TopicQos,
    ) -> Result<(), SecurityException> {
        if let Some(ref mut f) = self.check_create_topic_fn {
            f(permissions_handle, domain_id, topic_name, qos)
        } else {
            Ok(())
        }
    }

    fn check_local_datawriter_register_instance(
        &mut self,
        _permissions_handle: &Self::PermissionsHandle,
        _writer: &PublicationBuiltinTopicData,
        _key: &InstanceHandle,
    ) -> Result<(), SecurityException> {
        Ok(())
    }

    fn check_local_datawriter_dispose_instance(
        &mut self,
        _permissions_handle: &Self::PermissionsHandle,
        _writer: &PublicationBuiltinTopicData,
        _key: &InstanceHandle,
    ) -> Result<(), SecurityException> {
        Ok(())
    }

    fn check_remote_participant(
        &mut self,
        permissions_handle: &Self::PermissionsHandle,
        domain_id: DomainId,
        participant_data: &ParticipantBuiltinTopicData,
    ) -> Result<(), SecurityException> {
        if let Some(ref mut f) = self.check_remote_participant_fn {
            f(permissions_handle, domain_id, participant_data)
        } else {
            Ok(())
        }
    }

    fn check_remote_datawriter(
        &mut self,
        permissions_handle: &Self::PermissionsHandle,
        domain_id: DomainId,
        publication_data: &PublicationBuiltinTopicData,
    ) -> Result<(), SecurityException> {
        if let Some(ref mut f) = self.check_remote_datawriter_fn {
            f(permissions_handle, domain_id, publication_data)
        } else {
            Ok(())
        }
    }

    fn check_remote_datareader(
        &mut self,
        permissions_handle: &Self::PermissionsHandle,
        domain_id: DomainId,
        subscription_data: &SubscriptionBuiltinTopicData,
    ) -> Result<CheckRemoteDataReaderOut, SecurityException> {
        if let Some(ref mut f) = self.check_remote_datareader_fn {
            f(permissions_handle, domain_id, subscription_data)
        } else {
            Ok(CheckRemoteDataReaderOut::default())
        }
    }

    fn check_remote_topic(
        &mut self,
        permissions_handle: &Self::PermissionsHandle,
        domain_id: DomainId,
        topic_data: &TopicBuiltinTopicData,
    ) -> Result<(), SecurityException> {
        if let Some(ref mut f) = self.check_remote_topic_fn {
            f(permissions_handle, domain_id, topic_data)
        } else {
            Ok(())
        }
    }

    fn check_local_datawriter_match(
        &mut self,
        writer_permissions_handle: &Self::PermissionsHandle,
        reader_permissions_handle: &Self::PermissionsHandle,
        publication_data: &PublicationBuiltinTopicData,
        subscription_data: &SubscriptionBuiltinTopicData,
    ) -> Result<(), SecurityException> {
        if let Some(ref mut f) = self.check_local_datawriter_match_fn {
            f(
                writer_permissions_handle,
                reader_permissions_handle,
                publication_data,
                subscription_data,
            )
        } else {
            Ok(())
        }
    }

    fn check_local_datareader_match(
        &mut self,
        reader_permissions_handle: &Self::PermissionsHandle,
        writer_permissions_handle: &Self::PermissionsHandle,
        subscription_data: &SubscriptionBuiltinTopicData,
        publication_data: &PublicationBuiltinTopicData,
    ) -> Result<(), SecurityException> {
        if let Some(ref mut f) = self.check_local_datareader_match_fn {
            f(
                reader_permissions_handle,
                writer_permissions_handle,
                subscription_data,
                publication_data,
            )
        } else {
            Ok(())
        }
    }

    fn check_remote_datawriter_register_instance(
        &mut self,
        permissions_handle: &Self::PermissionsHandle,
        reader: &SubscriptionBuiltinTopicData,
        publication_handle: &InstanceHandle,
        key: &InstanceHandle,
    ) -> Result<(), SecurityException> {
        if let Some(ref mut f) = self.check_remote_datawriter_register_instance_fn {
            f(permissions_handle, reader, publication_handle, key)
        } else {
            Ok(())
        }
    }

    fn check_remote_datawriter_dispose_instance(
        &mut self,
        permissions_handle: &Self::PermissionsHandle,
        reader: &SubscriptionBuiltinTopicData,
        publication_handle: &InstanceHandle,
        key: &InstanceHandle,
    ) -> Result<(), SecurityException> {
        if let Some(ref mut f) = self.check_remote_datawriter_dispose_instance_fn {
            f(permissions_handle, reader, publication_handle, key)
        } else {
            Ok(())
        }
    }

    fn get_permissions_token(
        &mut self,
        handle: &Self::PermissionsHandle,
    ) -> Result<PermissionsToken, SecurityException> {
        if let Some(ref mut f) = self.get_permissions_token_fn {
            f(handle)
        } else {
            Ok(PermissionsToken::default())
        }
    }

    fn get_permissions_credential_token(
        &mut self,
        _handle: &Self::PermissionsHandle,
    ) -> Result<PermissionsCredentialToken, SecurityException> {
        Ok(PermissionsCredentialToken::default())
    }

    fn set_listener<L>(&mut self, _listener: Option<L>) -> Result<(), SecurityException>
    where
        L: AccessControlListener<PermissionsHandle = Self::PermissionsHandle>,
    {
        Ok(())
    }

    fn return_permissions_token(
        &mut self,
        _token: PermissionsToken,
    ) -> Result<(), SecurityException> {
        Ok(())
    }

    fn return_permissions_credential_token(
        &mut self,
        _permissions_credential_token: PermissionsCredentialToken,
    ) -> Result<(), SecurityException> {
        Ok(())
    }

    fn get_participant_security_config(
        &mut self,
        handle: &Self::PermissionsHandle,
    ) -> Result<ParticipantSecurityConfig, SecurityException> {
        if let Some(ref mut f) = self.get_participant_security_config_fn {
            f(handle)
        } else {
            Ok(ParticipantSecurityConfig::default())
        }
    }

    fn get_topic_security_config(
        &mut self,
        permissions_handle: &Self::PermissionsHandle,
        topic_name: &str,
    ) -> Result<TopicSecurityConfig, SecurityException> {
        if let Some(ref mut f) = self.get_topic_security_config_fn {
            f(permissions_handle, topic_name)
        } else {
            Ok(TopicSecurityConfig::default())
        }
    }

    fn get_datawriter_security_config(
        &mut self,
        permissions_handle: &Self::PermissionsHandle,
        topic_name: &str,
        partition: &PartitionQosPolicy,
        data_tag: &DataTagQosPolicy,
    ) -> Result<EndpointSecurityConfig, SecurityException> {
        if let Some(ref mut f) = self.get_datawriter_security_config_fn {
            f(permissions_handle, topic_name, partition, data_tag)
        } else {
            Ok(EndpointSecurityConfig::default())
        }
    }

    fn get_datareader_security_config(
        &mut self,
        permissions_handle: &Self::PermissionsHandle,
        topic_name: &str,
        partition: &PartitionQosPolicy,
        data_tag: &DataTagQosPolicy,
    ) -> Result<EndpointSecurityConfig, SecurityException> {
        if let Some(ref mut f) = self.get_datareader_security_config_fn {
            f(permissions_handle, topic_name, partition, data_tag)
        } else {
            Ok(EndpointSecurityConfig::default())
        }
    }

    fn return_participant_security_config(
        &mut self,
        _attributes: ParticipantSecurityConfig,
    ) -> Result<(), SecurityException> {
        Ok(())
    }

    fn return_topic_security_config(
        &mut self,
        _attributes: TopicSecurityConfig,
    ) -> Result<(), SecurityException> {
        Ok(())
    }

    fn return_datawriter_security_config(
        &mut self,
        _attributes: EndpointSecurityConfig,
    ) -> Result<(), SecurityException> {
        Ok(())
    }

    fn return_datareader_security_config(
        &mut self,
        _attributes: EndpointSecurityConfig,
    ) -> Result<(), SecurityException> {
        Ok(())
    }
}

#[derive(Default)]
#[allow(clippy::type_complexity)]
pub struct StubCryptographic {
    pub next_handle: u64,
    pub register_local_participant_fn: Option<
        Box<
            dyn FnMut(
                    &[dust_dds::rtps::types::Property],
                    &ParticipantSecurityConfig,
                ) -> Result<
                    dust_dds::security::plugins::cryptographic::RegisterLocalParticipantOut<u64>,
                    SecurityException,
                > + Send,
        >,
    >,
    pub register_matched_remote_participant_fn:
        Option<Box<dyn FnMut(&u64) -> Result<u64, SecurityException> + Send>>,
    pub register_local_datawriter_fn: Option<
        Box<
            dyn FnMut(
                    &u64,
                    &[dust_dds::rtps::types::Property],
                    &EndpointSecurityConfig,
                    Guid,
                ) -> Result<
                    dust_dds::security::plugins::cryptographic::RegisterLocalDatawriterOut<u64>,
                    SecurityException,
                > + Send,
        >,
    >,
    pub register_matched_remote_datareader_fn:
        Option<Box<dyn FnMut(&u64, &u64, bool) -> Result<u64, SecurityException> + Send>>,
    pub register_local_datareader_fn: Option<
        Box<
            dyn FnMut(
                    &u64,
                    &[dust_dds::rtps::types::Property],
                    &EndpointSecurityConfig,
                    Guid,
                ) -> Result<
                    dust_dds::security::plugins::cryptographic::RegisterLocalDatareaderOut<u64>,
                    SecurityException,
                > + Send,
        >,
    >,
    pub register_matched_remote_datawriter_fn:
        Option<Box<dyn FnMut(&u64, &u64) -> Result<u64, SecurityException> + Send>>,
    pub unregister_participant_fn:
        Option<Box<dyn FnMut(u64) -> Result<(), SecurityException> + Send>>,
    pub unregister_datawriter_fn:
        Option<Box<dyn FnMut(u64) -> Result<(), SecurityException> + Send>>,
    pub unregister_datareader_fn:
        Option<Box<dyn FnMut(u64) -> Result<(), SecurityException> + Send>>,
    pub create_local_participant_crypto_tokens_fn: Option<
        Box<
            dyn FnMut(
                    &u64,
                    &u64,
                    dust_dds::security::types::CryptoTransformKeyRevisionIntHolder,
                ) -> Result<
                    dust_dds::security::types::ParticipantCryptoTokenSeq,
                    SecurityException,
                > + Send,
        >,
    >,
    pub set_remote_participant_crypto_tokens_fn: Option<
        Box<
            dyn FnMut(
                    &u64,
                    &u64,
                    dust_dds::security::types::ParticipantCryptoTokenSeq,
                ) -> Result<(), SecurityException>
                + Send,
        >,
    >,
    pub create_local_datawriter_crypto_tokens_fn: Option<
        Box<
            dyn FnMut(
                    &u64,
                    &u64,
                    dust_dds::security::types::CryptoTransformKeyRevisionIntHolder,
                ) -> Result<
                    dust_dds::security::types::DatawriterCryptoTokenSeq,
                    SecurityException,
                > + Send,
        >,
    >,
    pub set_remote_datawriter_crypto_tokens_fn: Option<
        Box<
            dyn FnMut(
                    &u64,
                    &u64,
                    dust_dds::security::types::DatawriterCryptoTokenSeq,
                ) -> Result<(), SecurityException>
                + Send,
        >,
    >,
    pub create_local_datareader_crypto_tokens_fn: Option<
        Box<
            dyn FnMut(
                    &u64,
                    &u64,
                    dust_dds::security::types::CryptoTransformKeyRevisionIntHolder,
                ) -> Result<
                    dust_dds::security::types::DatareaderCryptoTokenSeq,
                    SecurityException,
                > + Send,
        >,
    >,
    pub set_remote_datareader_crypto_tokens_fn: Option<
        Box<
            dyn FnMut(
                    &u64,
                    &u64,
                    dust_dds::security::types::DatareaderCryptoTokenSeq,
                ) -> Result<(), SecurityException>
                + Send,
        >,
    >,
    pub return_crypto_tokens_fn: Option<
        Box<
            dyn FnMut(dust_dds::security::types::CryptoTokenSeq) -> Result<(), SecurityException>
                + Send,
        >,
    >,
}

impl StubCryptographic {
    fn alloc_handle(&mut self) -> u64 {
        self.next_handle += 1;
        self.next_handle
    }
}

impl dust_dds::security::plugins::cryptographic::Cryptographic for StubCryptographic {}

impl dust_dds::security::plugins::cryptographic::CryptoKeyFactory for StubCryptographic {
    type ParticipantCryptoHandle = u64;
    type DatawriterCryptoHandle = u64;
    type DatareaderCryptoHandle = u64;

    fn register_local_participant<'a, A, C>(
        &mut self,
        _auth_plugin: &mut A,
        _access_control_plugin: &mut C,
        _participant_identity: &A::IdentityHandle,
        _participant_permissions: &C::PermissionsHandle,
        participant_properties: impl Iterator<Item = &'a dust_dds::rtps::types::Property>,
        participant_security_config: &ParticipantSecurityConfig,
    ) -> Result<
        dust_dds::security::plugins::cryptographic::RegisterLocalParticipantOut<
            Self::ParticipantCryptoHandle,
        >,
        SecurityException,
    >
    where
        A: Authentication,
        C: AccessControl,
    {
        let props: Vec<dust_dds::rtps::types::Property> = participant_properties.cloned().collect();
        if let Some(ref mut f) = self.register_local_participant_fn {
            f(&props, participant_security_config)
        } else {
            Ok(
                dust_dds::security::plugins::cryptographic::RegisterLocalParticipantOut {
                    participant_crypto_handle: self.alloc_handle(),
                    adjusted_algorithm_info: participant_security_config.algorithm_info,
                },
            )
        }
    }

    fn register_matched_remote_participant<A, C>(
        &mut self,
        local_participant_crypto_handle: &Self::ParticipantCryptoHandle,
        _remote_participant_identity: &A::IdentityHandle,
        _remote_participant_permissions: &C::PermissionsHandle,
        _shared_secret: &A::SharedSecretHandle,
    ) -> Result<Self::ParticipantCryptoHandle, SecurityException>
    where
        A: Authentication,
        C: AccessControl,
    {
        if let Some(ref mut f) = self.register_matched_remote_participant_fn {
            f(local_participant_crypto_handle)
        } else {
            Ok(self.alloc_handle())
        }
    }

    fn register_local_datawriter(
        &mut self,
        participant_crypto: &Self::ParticipantCryptoHandle,
        local_datawriter_properties: &[dust_dds::rtps::types::Property],
        datawriter_security_config: &EndpointSecurityConfig,
        endpoint_guid: Guid,
    ) -> Result<
        dust_dds::security::plugins::cryptographic::RegisterLocalDatawriterOut<
            Self::DatawriterCryptoHandle,
        >,
        SecurityException,
    > {
        if let Some(ref mut f) = self.register_local_datawriter_fn {
            f(
                participant_crypto,
                local_datawriter_properties,
                datawriter_security_config,
                endpoint_guid,
            )
        } else {
            Ok(
                dust_dds::security::plugins::cryptographic::RegisterLocalDatawriterOut {
                    datawriter_crypto_handle: self.alloc_handle(),
                    adjusted_algorithm_info: datawriter_security_config.algorithm_info,
                },
            )
        }
    }

    fn register_matched_remote_datareader<A>(
        &mut self,
        local_datawriter_crypto_handle: &Self::DatawriterCryptoHandle,
        remote_participant_crypto: &Self::ParticipantCryptoHandle,
        _shared_secret: &A::SharedSecretHandle,
        relay_only: bool,
    ) -> Result<Self::DatareaderCryptoHandle, SecurityException>
    where
        A: Authentication,
    {
        if let Some(ref mut f) = self.register_matched_remote_datareader_fn {
            f(
                local_datawriter_crypto_handle,
                remote_participant_crypto,
                relay_only,
            )
        } else {
            Ok(self.alloc_handle())
        }
    }

    fn register_local_datareader(
        &mut self,
        participant_crypto: &Self::ParticipantCryptoHandle,
        local_datareader_properties: &[dust_dds::rtps::types::Property],
        datareader_security_config: &EndpointSecurityConfig,
        endpoint_guid: Guid,
    ) -> Result<
        dust_dds::security::plugins::cryptographic::RegisterLocalDatareaderOut<
            Self::DatareaderCryptoHandle,
        >,
        SecurityException,
    > {
        if let Some(ref mut f) = self.register_local_datareader_fn {
            f(
                participant_crypto,
                local_datareader_properties,
                datareader_security_config,
                endpoint_guid,
            )
        } else {
            Ok(
                dust_dds::security::plugins::cryptographic::RegisterLocalDatareaderOut {
                    datareader_crypto_handle: self.alloc_handle(),
                    adjusted_algorithm_info: datareader_security_config.algorithm_info,
                },
            )
        }
    }

    fn register_matched_remote_datawriter<A>(
        &mut self,
        local_datareader_crypto_handle: &Self::DatareaderCryptoHandle,
        remote_participant_crypto: &Self::ParticipantCryptoHandle,
        _shared_secret: &A::SharedSecretHandle,
    ) -> Result<Self::DatawriterCryptoHandle, SecurityException>
    where
        A: Authentication,
    {
        if let Some(ref mut f) = self.register_matched_remote_datawriter_fn {
            f(local_datareader_crypto_handle, remote_participant_crypto)
        } else {
            Ok(self.alloc_handle())
        }
    }

    fn revise_local_entity_keys(
        &mut self,
        _participant_crypto_handle: &Self::ParticipantCryptoHandle,
    ) -> Result<dust_dds::security::types::CryptoTransformKeyRevisionIntHolder, SecurityException>
    {
        Ok(1)
    }

    fn activate_key_revision(
        &mut self,
        _participant_crypto_handle: &Self::ParticipantCryptoHandle,
        _key_revision: dust_dds::security::types::CryptoTransformKeyRevisionIntHolder,
    ) -> Result<(), SecurityException> {
        Ok(())
    }

    fn unregister_participant(
        &mut self,
        participant_crypto_handle: Self::ParticipantCryptoHandle,
    ) -> Result<(), SecurityException> {
        if let Some(ref mut f) = self.unregister_participant_fn {
            f(participant_crypto_handle)
        } else {
            Ok(())
        }
    }

    fn unregister_datawriter(
        &mut self,
        datawriter_crypto_handle: Self::DatawriterCryptoHandle,
    ) -> Result<(), SecurityException> {
        if let Some(ref mut f) = self.unregister_datawriter_fn {
            f(datawriter_crypto_handle)
        } else {
            Ok(())
        }
    }

    fn unregister_datareader(
        &mut self,
        datareader_crypto_handle: Self::DatareaderCryptoHandle,
    ) -> Result<(), SecurityException> {
        if let Some(ref mut f) = self.unregister_datareader_fn {
            f(datareader_crypto_handle)
        } else {
            Ok(())
        }
    }
}

impl dust_dds::security::plugins::cryptographic::CryptoKeyExchange for StubCryptographic {
    type ParticipantCryptoHandle = u64;
    type DatawriterCryptoHandle = u64;
    type DatareaderCryptoHandle = u64;

    fn create_local_participant_crypto_tokens(
        &mut self,
        local_participant_crypto: &Self::ParticipantCryptoHandle,
        remote_participant_crypto: &Self::ParticipantCryptoHandle,
        key_revision: dust_dds::security::types::CryptoTransformKeyRevisionIntHolder,
    ) -> Result<dust_dds::security::types::ParticipantCryptoTokenSeq, SecurityException> {
        if let Some(ref mut f) = self.create_local_participant_crypto_tokens_fn {
            f(
                local_participant_crypto,
                remote_participant_crypto,
                key_revision,
            )
        } else {
            Ok(Vec::new())
        }
    }

    fn set_remote_participant_crypto_tokens(
        &mut self,
        local_participant_crypto: &Self::ParticipantCryptoHandle,
        remote_participant_crypto: &Self::ParticipantCryptoHandle,
        remote_participant_tokens: dust_dds::security::types::ParticipantCryptoTokenSeq,
    ) -> Result<(), SecurityException> {
        if let Some(ref mut f) = self.set_remote_participant_crypto_tokens_fn {
            f(
                local_participant_crypto,
                remote_participant_crypto,
                remote_participant_tokens,
            )
        } else {
            Ok(())
        }
    }

    fn create_local_datawriter_crypto_tokens(
        &mut self,
        local_datawriter_crypto: &Self::DatawriterCryptoHandle,
        remote_datareader_crypto: &Self::DatareaderCryptoHandle,
        key_revision: dust_dds::security::types::CryptoTransformKeyRevisionIntHolder,
    ) -> Result<dust_dds::security::types::DatawriterCryptoTokenSeq, SecurityException> {
        if let Some(ref mut f) = self.create_local_datawriter_crypto_tokens_fn {
            f(
                local_datawriter_crypto,
                remote_datareader_crypto,
                key_revision,
            )
        } else {
            Ok(Vec::new())
        }
    }

    fn set_remote_datawriter_crypto_tokens(
        &mut self,
        remote_datawriter_crypto: &Self::DatawriterCryptoHandle,
        local_datareader_crypto: &Self::DatareaderCryptoHandle,
        remote_datawriter_tokens: dust_dds::security::types::DatawriterCryptoTokenSeq,
    ) -> Result<(), SecurityException> {
        if let Some(ref mut f) = self.set_remote_datawriter_crypto_tokens_fn {
            f(
                remote_datawriter_crypto,
                local_datareader_crypto,
                remote_datawriter_tokens,
            )
        } else {
            Ok(())
        }
    }

    fn create_local_datareader_crypto_tokens(
        &mut self,
        local_datareader_crypto: &Self::DatareaderCryptoHandle,
        remote_datawriter_crypto: &Self::DatawriterCryptoHandle,
        key_revision: dust_dds::security::types::CryptoTransformKeyRevisionIntHolder,
    ) -> Result<dust_dds::security::types::DatareaderCryptoTokenSeq, SecurityException> {
        if let Some(ref mut f) = self.create_local_datareader_crypto_tokens_fn {
            f(
                local_datareader_crypto,
                remote_datawriter_crypto,
                key_revision,
            )
        } else {
            Ok(Vec::new())
        }
    }

    fn set_remote_datareader_crypto_tokens(
        &mut self,
        remote_datareader_crypto: &Self::DatareaderCryptoHandle,
        local_datawriter_crypto: &Self::DatawriterCryptoHandle,
        remote_datareader_tokens: dust_dds::security::types::DatareaderCryptoTokenSeq,
    ) -> Result<(), SecurityException> {
        if let Some(ref mut f) = self.set_remote_datareader_crypto_tokens_fn {
            f(
                remote_datareader_crypto,
                local_datawriter_crypto,
                remote_datareader_tokens,
            )
        } else {
            Ok(())
        }
    }

    fn return_crypto_tokens(
        &mut self,
        crypto_tokens: dust_dds::security::types::CryptoTokenSeq,
    ) -> Result<(), SecurityException> {
        if let Some(ref mut f) = self.return_crypto_tokens_fn {
            f(crypto_tokens)
        } else {
            Ok(())
        }
    }
}

impl dust_dds::security::plugins::cryptographic::CryptoTransform for StubCryptographic {
    type DatawriterCryptoHandle = u64;
    type DatareaderCryptoHandle = u64;
    type ParticipantCryptoHandle = u64;

    fn encode_serialized_payload(
        &mut self,
        _plain_buffer: &[u8],
        _sending_datawriter_crypto: &Self::DatawriterCryptoHandle,
        _encoded_buffer: &mut [u8],
        _extra_inline_qos: &mut [u8],
    ) -> Result<
        dust_dds::security::plugins::cryptographic::EncodeSerializedPayloadOut,
        SecurityException,
    > {
        unreachable!("CryptoTransform not invoked in 9.8.9/9.8.10 tests")
    }

    fn encode_datawriter_submessage(
        &mut self,
        _plain_rtps_submessage: &[u8],
        _sending_datawriter_crypto: &Self::DatawriterCryptoHandle,
        _receiving_datareader_crypto_list: &[Self::DatareaderCryptoHandle],
        _receiving_datareader_crypto_list_index: usize,
        _encoded_rtps_submessage: &mut [u8],
    ) -> Result<
        dust_dds::security::plugins::cryptographic::EncodeDatawriterSubmessageOut,
        SecurityException,
    > {
        unreachable!("CryptoTransform not invoked in 9.8.9/9.8.10 tests")
    }

    fn encode_datareader_submessage(
        &mut self,
        _plain_rtps_submessage: &[u8],
        _sending_datareader_crypto: &Self::DatareaderCryptoHandle,
        _receiving_datawriter_crypto_list: &[Self::DatawriterCryptoHandle],
        _encoded_rtps_submessage: &mut [u8],
    ) -> Result<usize, SecurityException> {
        unreachable!("CryptoTransform not invoked in 9.8.9/9.8.10 tests")
    }

    fn encode_rtps_message(
        &mut self,
        _plain_rtps_message: &[u8],
        _sending_participant_crypto: &Self::ParticipantCryptoHandle,
        _receiving_participant_crypto_list: &[Self::ParticipantCryptoHandle],
        _receiving_participant_crypto_list_index: usize,
        _transform_with_psk: bool,
        _encoded_rtps_message: &mut [u8],
    ) -> Result<
        Option<dust_dds::security::plugins::cryptographic::EncodeRtpsMessageOut>,
        SecurityException,
    > {
        unreachable!("CryptoTransform not invoked in 9.8.9/9.8.10 tests")
    }

    fn decode_rtps_message(
        &mut self,
        _encoded_rtps_message: &[u8],
        _receiving_participant_crypto: &Self::ParticipantCryptoHandle,
        _sending_participant_crypto: &Self::ParticipantCryptoHandle,
        _plain_rtps_message: &mut [u8],
    ) -> Result<usize, SecurityException> {
        unreachable!("CryptoTransform not invoked in 9.8.9/9.8.10 tests")
    }

    fn preprocess_secure_submsg(
        &mut self,
        _encoded_rtps_submessage: &[u8],
        _receiving_participant_crypto: &Self::ParticipantCryptoHandle,
        _sending_participant_crypto: &Self::ParticipantCryptoHandle,
    ) -> Result<
        dust_dds::security::plugins::cryptographic::PreprocessSecureSubmsgOut<
            Self::DatawriterCryptoHandle,
            Self::DatareaderCryptoHandle,
        >,
        SecurityException,
    > {
        unreachable!("CryptoTransform not invoked in 9.8.9/9.8.10 tests")
    }

    fn decode_datawriter_submessage(
        &mut self,
        _encoded_rtps_submessage: &[u8],
        _receiving_datareader_crypto: &Self::DatareaderCryptoHandle,
        _sending_datawriter_crypto: &Self::DatawriterCryptoHandle,
        _plain_rtps_submessage: &mut [u8],
    ) -> Result<usize, SecurityException> {
        unreachable!("CryptoTransform not invoked in 9.8.9/9.8.10 tests")
    }

    fn decode_datareader_submessage(
        &mut self,
        _encoded_rtps_submessage: &[u8],
        _receiving_datawriter_crypto: &Self::DatawriterCryptoHandle,
        _sending_datareader_crypto: &Self::DatareaderCryptoHandle,
        _plain_rtps_submessage: &mut [u8],
    ) -> Result<usize, SecurityException> {
        unreachable!("CryptoTransform not invoked in 9.8.9/9.8.10 tests")
    }

    fn decode_serialized_payload(
        &mut self,
        _encoded_buffer: &[u8],
        _inline_qos: &[u8],
        _receiving_reader_crypto: &Self::DatareaderCryptoHandle,
        _sending_datawriter_crypto: &Self::DatawriterCryptoHandle,
        _plain_buffer: &mut [u8],
    ) -> Result<usize, SecurityException> {
        unreachable!("CryptoTransform not invoked in 9.8.9/9.8.10 tests")
    }
}
