mod domain_id_generator;
mod security_stubs;

use std::time::Instant;

use dust_dds::{
    builtin_topics::{
        DCPS_PARTICIPANTS_SECURE, DCPS_PUBLICATION, DCPS_PUBLICATIONS_SECURE, DCPS_SUBSCRIPTION,
        DCPS_SUBSCRIPTIONS_SECURE, ParticipantBuiltinTopicDataSecure, PublicationBuiltinTopicData,
        PublicationBuiltinTopicDataSecure, SubscriptionBuiltinTopicData,
        SubscriptionBuiltinTopicDataSecure,
    },
    domain::domain_participant_factory::DomainParticipantFactory,
    infrastructure::{
        error::DdsError,
        listener::NO_LISTENER,
        qos::QosKind,
        qos_policy::ReliabilityQosPolicyKind,
        sample_info::{ANY_INSTANCE_STATE, ANY_SAMPLE_STATE, ANY_VIEW_STATE},
        status::NO_STATUS,
    },
    security::{
        builtin_constants::ENTITYID_SPDP_RELIABLE_BUILTIN_PARTICIPANT_SECURE_READER,
        plugins::{
            authentication::ValidationResult,
            types::{DdsSecurityPlugins, SecurityException},
        },
        types::{
            CryptoAlgorithmRequirements, DataHolder, EndpointSecurityAlgorithmInfo,
            EndpointSecurityConfig, EndpointSecurityProtectionInfo,
            EndpointSecuritySymmetricCipherAlgorithmInfo, IdentityToken,
            ParticipantSecurityAlgorithmInfo, ParticipantSecurityConfig,
            ParticipantSecurityDigitalSignatureAlgorithmInfo,
            ParticipantSecurityKeyEstablishmentAlgorithmInfo,
            ParticipantSecuritySymmetricCipherAlgorithmInfo, PermissionsToken, TopicSecurityConfig,
        },
    },
    topic_definition::topic_description::TopicDescription,
};

use domain_id_generator::TEST_DOMAIN_ID_GENERATOR;
use security_stubs::{StubAccessControl, StubAuthentication};

#[test]
fn create_participant_when_validate_local_identity_returns_error_should_fail() {
    let auth = StubAuthentication {
        validate_local_identity_fn: Some(Box::new(|_, _, _| {
            ValidationResult::ValidationFailed(SecurityException::default())
        })),
        ..Default::default()
    };

    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();
    let security_plugins = DdsSecurityPlugins {
        access_control_plugin: (),
        authentication_plugin: auth,
        cryptographic_plugin: (),
    };

    let participant_factory = DomainParticipantFactory::get_instance();
    assert!(matches!(
        participant_factory
            .participant_builder(domain_id)
            .security(security_plugins)
            .create(),
        Err(DdsError::NotAllowedBySecurity)
    ));
}

#[test]
fn create_participant_when_validate_local_permissions_returns_error_should_fail() {
    let access = StubAccessControl {
        validate_local_permissions_fn: Some(Box::new(|_, _| Err(SecurityException::default()))),
        ..Default::default()
    };

    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();
    let security_plugins = DdsSecurityPlugins {
        access_control_plugin: access,
        authentication_plugin: StubAuthentication::default(),
        cryptographic_plugin: (),
    };

    let participant_factory = DomainParticipantFactory::get_instance();
    assert!(matches!(
        participant_factory
            .participant_builder(domain_id)
            .security(security_plugins)
            .create(),
        Err(DdsError::NotAllowedBySecurity)
    ));
}

#[test]
fn create_participant_when_check_create_participant_returns_error_should_fail() {
    let access = StubAccessControl {
        check_create_participant_fn: Some(Box::new(|_, _, _| Err(SecurityException::default()))),
        ..Default::default()
    };

    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();
    let security_plugins = DdsSecurityPlugins {
        access_control_plugin: access,
        authentication_plugin: StubAuthentication::default(),
        cryptographic_plugin: (),
    };

    let participant_factory = DomainParticipantFactory::get_instance();
    assert!(matches!(
        participant_factory
            .participant_builder(domain_id)
            .security(security_plugins)
            .create(),
        Err(DdsError::NotAllowedBySecurity)
    ));
}

#[test]
fn participant_propagates_security_data_on_discovery() {
    let expected_identity_token = IdentityToken(DataHolder {
        class_id: "mock_identity_token".to_string(),
        ..Default::default()
    });
    let expected_permissions_token = PermissionsToken(DataHolder {
        class_id: "mock_permissions_token".to_string(),
        ..Default::default()
    });
    let expected_security_config = ParticipantSecurityConfig {
        is_rtps_axk_protected: true,
        is_discovery_protected: true,
        is_liveliness_protected: false,
        is_key_revision_enabled: true,
        is_rtps_psk_protected: false,
        allow_unauthenticated_participants: true,
        is_access_protected: true,
        plugin_participant_attributes: 1234,
        ac_endpoint_properties: Default::default(),
        algorithm_info: ParticipantSecurityAlgorithmInfo {
            digital_signature: ParticipantSecurityDigitalSignatureAlgorithmInfo {
                trust_chain: CryptoAlgorithmRequirements {
                    supported_mask: 1,
                    required_mask: 1,
                },
                message_auth: CryptoAlgorithmRequirements {
                    supported_mask: 2,
                    required_mask: 2,
                },
            },
            key_establishment: ParticipantSecurityKeyEstablishmentAlgorithmInfo {
                shared_secret: CryptoAlgorithmRequirements {
                    supported_mask: 3,
                    required_mask: 3,
                },
            },
            symmetric_cipher: ParticipantSecuritySymmetricCipherAlgorithmInfo {
                supported_mask: 4,
                builtin_endpoints_required_mask: 4,
                builtin_kx_endpoints_required_mask: 4,
                user_endpoints_default_required_mask: 4,
            },
        },
    };

    let make_security_plugins = || {
        let id_token = expected_identity_token.clone();
        let auth = StubAuthentication {
            get_identity_token_fn: Some(Box::new(move |_| Ok(id_token.clone()))),
            ..Default::default()
        };

        let perm_token = expected_permissions_token.clone();
        let sec_config = expected_security_config.clone();
        let access = StubAccessControl {
            get_permissions_token_fn: Some(Box::new(move |_| Ok(perm_token.clone()))),
            get_participant_security_config_fn: Some(Box::new(move |_| Ok(sec_config.clone()))),
            ..Default::default()
        };

        DdsSecurityPlugins {
            access_control_plugin: access,
            authentication_plugin: auth,
            cryptographic_plugin: (),
        }
    };

    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();
    let participant_factory = DomainParticipantFactory::get_instance();

    let participant1 = participant_factory
        .participant_builder(domain_id)
        .security(make_security_plugins())
        .create()
        .unwrap();

    let participant2 = participant_factory
        .participant_builder(domain_id)
        .security(make_security_plugins())
        .create()
        .unwrap();

    let start = Instant::now();
    loop {
        if participant1.get_discovered_participants().unwrap().len() == 2
            && participant2.get_discovered_participants().unwrap().len() == 2
        {
            break;
        }
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!("Participants not discovered within timeout");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    assert_eq!(participant1.get_discovered_participants().unwrap().len(), 2);
    assert_eq!(participant2.get_discovered_participants().unwrap().len(), 2);

    let discovered = participant2.get_discovered_participants().unwrap();
    let remote_handle = discovered
        .into_iter()
        .find(|h| h.as_ref() == participant1.get_instance_handle().as_ref())
        .expect("Participant 1 must be in discovered list of participant 2");
    let participant_data = participant2
        .get_discovered_participant_data(remote_handle)
        .unwrap();

    assert_eq!(
        participant_data.key().value,
        *participant1.get_instance_handle().as_ref()
    );
    assert_eq!(
        participant_data.identity_token(),
        &Some(expected_identity_token)
    );
    assert_eq!(
        participant_data.permissions_token(),
        &Some(expected_permissions_token)
    );
    assert_eq!(
        participant_data.protection_info(),
        &Some((&expected_security_config).into())
    );
    assert_eq!(
        participant_data.digital_signature(),
        &Some(expected_security_config.algorithm_info.digital_signature)
    );
    assert_eq!(
        participant_data.key_establishment(),
        &Some(expected_security_config.algorithm_info.key_establishment)
    );
    assert_eq!(
        participant_data.symmetric_cipher(),
        &Some(expected_security_config.algorithm_info.symmetric_cipher)
    );
}

#[test]
fn when_allow_unauthenticated_false_non_secure_participant_is_rejected() {
    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();

    let sec_config = ParticipantSecurityConfig {
        allow_unauthenticated_participants: false,
        ..Default::default()
    };
    let access = StubAccessControl {
        get_participant_security_config_fn: Some(Box::new(move |_| Ok(sec_config.clone()))),
        ..Default::default()
    };
    let auth = StubAuthentication {
        validate_local_identity_fn: Some(Box::new(|_, _, candidate_guid| {
            let mut prefix = candidate_guid.prefix();
            prefix[11] = 1;
            dust_dds::security::plugins::authentication::ValidationResult::ValidationOk(
                dust_dds::security::plugins::authentication::ValidateLocalIdentityOut {
                    local_identity_handle: 1,
                    adjusted_participant_guid: dust_dds::transport::types::Guid::new(
                        prefix,
                        candidate_guid.entity_id(),
                    ),
                },
            )
        })),
        ..Default::default()
    };
    let security_plugins = DdsSecurityPlugins {
        access_control_plugin: access,
        authentication_plugin: auth,
        cryptographic_plugin: (),
    };
    let factory = DomainParticipantFactory::get_instance();
    let secure_participant = factory
        .participant_builder(domain_id)
        .security(security_plugins)
        .create()
        .unwrap();

    let non_secure_participant = factory
        .create_participant(domain_id, QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();

    // Wait until non-secure participant has received the secure participant's announcement
    let start = Instant::now();
    loop {
        if non_secure_participant
            .get_discovered_participants()
            .unwrap()
            .len()
            == 2
        {
            break;
        }
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!("Non-secure participant did not discover secure participant within timeout");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    // Give a short grace period for secure participant to also have processed non-secure participant's announcement
    std::thread::sleep(std::time::Duration::from_millis(100));

    // Secure participant with allow_unauthenticated_participants=false must reject non-secure participant
    let secure_discovered = secure_participant.get_discovered_participants().unwrap();
    assert_eq!(
        secure_discovered.len(),
        1,
        "Secure participant should only see itself"
    );
    assert_eq!(
        secure_discovered[0].as_ref(),
        secure_participant.get_instance_handle().as_ref()
    );

    // Non-secure participant has no security enabled so it accepts the secure participant
    let non_secure_discovered = non_secure_participant
        .get_discovered_participants()
        .unwrap();
    assert_eq!(
        non_secure_discovered.len(),
        2,
        "Non-secure participant should see both"
    );
}

#[test]
fn when_allow_unauthenticated_false_incompatible_plugins_participant_is_rejected() {
    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();

    // Participant 1: Plugin A
    let sec_config1 = ParticipantSecurityConfig {
        allow_unauthenticated_participants: false,
        ..Default::default()
    };
    let access1 = StubAccessControl {
        get_participant_security_config_fn: Some(Box::new(move |_| Ok(sec_config1.clone()))),
        ..Default::default()
    };
    let auth1 = StubAuthentication {
        validate_local_identity_fn: Some(Box::new(|_, _, candidate_guid| {
            let mut prefix = candidate_guid.prefix();
            prefix[11] = 1;
            dust_dds::security::plugins::authentication::ValidationResult::ValidationOk(
                dust_dds::security::plugins::authentication::ValidateLocalIdentityOut {
                    local_identity_handle: 1,
                    adjusted_participant_guid: dust_dds::transport::types::Guid::new(
                        prefix,
                        candidate_guid.entity_id(),
                    ),
                },
            )
        })),
        get_identity_token_fn: Some(Box::new(|_| {
            Ok(IdentityToken(DataHolder {
                class_id: "PluginA:1.0".to_string(),
                ..Default::default()
            }))
        })),
        ..Default::default()
    };
    let plugins1 = DdsSecurityPlugins {
        access_control_plugin: access1,
        authentication_plugin: auth1,
        cryptographic_plugin: (),
    };

    // Participant 2: Plugin B (incompatible class_id)
    let sec_config2 = ParticipantSecurityConfig {
        allow_unauthenticated_participants: false,
        ..Default::default()
    };
    let access2 = StubAccessControl {
        get_participant_security_config_fn: Some(Box::new(move |_| Ok(sec_config2.clone()))),
        ..Default::default()
    };
    let auth2 = StubAuthentication {
        validate_local_identity_fn: Some(Box::new(|_, _, candidate_guid| {
            let mut prefix = candidate_guid.prefix();
            prefix[11] = 2;
            dust_dds::security::plugins::authentication::ValidationResult::ValidationOk(
                dust_dds::security::plugins::authentication::ValidateLocalIdentityOut {
                    local_identity_handle: 2,
                    adjusted_participant_guid: dust_dds::transport::types::Guid::new(
                        prefix,
                        candidate_guid.entity_id(),
                    ),
                },
            )
        })),
        get_identity_token_fn: Some(Box::new(|_| {
            Ok(IdentityToken(DataHolder {
                class_id: "PluginB:1.0".to_string(),
                ..Default::default()
            }))
        })),
        ..Default::default()
    };
    let plugins2 = DdsSecurityPlugins {
        access_control_plugin: access2,
        authentication_plugin: auth2,
        cryptographic_plugin: (),
    };

    let factory = DomainParticipantFactory::get_instance();
    let participant1 = factory
        .participant_builder(domain_id)
        .security(plugins1)
        .create()
        .unwrap();

    let participant2 = factory
        .participant_builder(domain_id)
        .security(plugins2)
        .create()
        .unwrap();

    std::thread::sleep(std::time::Duration::from_millis(500));

    // Both should reject each other because plugins are incompatible and allow_unauthenticated is false
    assert_eq!(participant1.get_discovered_participants().unwrap().len(), 1);
    assert_eq!(participant2.get_discovered_participants().unwrap().len(), 1);
}

#[test]
fn when_allow_unauthenticated_false_compatible_participant_is_accepted() {
    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();

    // Participant 1
    let sec_config1 = ParticipantSecurityConfig {
        allow_unauthenticated_participants: false,
        ..Default::default()
    };
    let access1 = StubAccessControl {
        get_participant_security_config_fn: Some(Box::new(move |_| Ok(sec_config1.clone()))),
        ..Default::default()
    };
    let auth1 = StubAuthentication {
        validate_local_identity_fn: Some(Box::new(|_, _, candidate_guid| {
            let mut prefix = candidate_guid.prefix();
            prefix[11] = 1;
            dust_dds::security::plugins::authentication::ValidationResult::ValidationOk(
                dust_dds::security::plugins::authentication::ValidateLocalIdentityOut {
                    local_identity_handle: 1,
                    adjusted_participant_guid: dust_dds::transport::types::Guid::new(
                        prefix,
                        candidate_guid.entity_id(),
                    ),
                },
            )
        })),
        get_identity_token_fn: Some(Box::new(|_| {
            Ok(IdentityToken(DataHolder {
                class_id: "PluginA:1.0".to_string(),
                ..Default::default()
            }))
        })),
        ..Default::default()
    };
    let plugins1 = DdsSecurityPlugins {
        access_control_plugin: access1,
        authentication_plugin: auth1,
        cryptographic_plugin: (),
    };

    // Participant 2 (compatible plugin class_id)
    let sec_config2 = ParticipantSecurityConfig {
        allow_unauthenticated_participants: false,
        ..Default::default()
    };
    let access2 = StubAccessControl {
        get_participant_security_config_fn: Some(Box::new(move |_| Ok(sec_config2.clone()))),
        ..Default::default()
    };
    let auth2 = StubAuthentication {
        validate_local_identity_fn: Some(Box::new(|_, _, candidate_guid| {
            let mut prefix = candidate_guid.prefix();
            prefix[11] = 2;
            dust_dds::security::plugins::authentication::ValidationResult::ValidationOk(
                dust_dds::security::plugins::authentication::ValidateLocalIdentityOut {
                    local_identity_handle: 2,
                    adjusted_participant_guid: dust_dds::transport::types::Guid::new(
                        prefix,
                        candidate_guid.entity_id(),
                    ),
                },
            )
        })),
        get_identity_token_fn: Some(Box::new(|_| {
            Ok(IdentityToken(DataHolder {
                class_id: "PluginA:1.0".to_string(),
                ..Default::default()
            }))
        })),
        ..Default::default()
    };
    let plugins2 = DdsSecurityPlugins {
        access_control_plugin: access2,
        authentication_plugin: auth2,
        cryptographic_plugin: (),
    };

    let factory = DomainParticipantFactory::get_instance();
    let participant1 = factory
        .participant_builder(domain_id)
        .security(plugins1)
        .create()
        .unwrap();

    let participant2 = factory
        .participant_builder(domain_id)
        .security(plugins2)
        .create()
        .unwrap();

    let start = Instant::now();
    loop {
        if participant1.get_discovered_participants().unwrap().len() == 2
            && participant2.get_discovered_participants().unwrap().len() == 2
        {
            break;
        }
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!("Participants not discovered within timeout");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    assert_eq!(participant1.get_discovered_participants().unwrap().len(), 2);
    assert_eq!(participant2.get_discovered_participants().unwrap().len(), 2);
}

#[test]
fn when_allow_unauthenticated_true_non_secure_participant_is_accepted() {
    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();

    let sec_config = ParticipantSecurityConfig {
        allow_unauthenticated_participants: true,
        ..Default::default()
    };
    let access = StubAccessControl {
        get_participant_security_config_fn: Some(Box::new(move |_| Ok(sec_config.clone()))),
        ..Default::default()
    };
    let auth = StubAuthentication {
        validate_local_identity_fn: Some(Box::new(|_, _, candidate_guid| {
            let mut prefix = candidate_guid.prefix();
            prefix[11] = 1;
            dust_dds::security::plugins::authentication::ValidationResult::ValidationOk(
                dust_dds::security::plugins::authentication::ValidateLocalIdentityOut {
                    local_identity_handle: 1,
                    adjusted_participant_guid: dust_dds::transport::types::Guid::new(
                        prefix,
                        candidate_guid.entity_id(),
                    ),
                },
            )
        })),
        ..Default::default()
    };
    let security_plugins = DdsSecurityPlugins {
        access_control_plugin: access,
        authentication_plugin: auth,
        cryptographic_plugin: (),
    };
    let factory = DomainParticipantFactory::get_instance();
    let secure_participant = factory
        .participant_builder(domain_id)
        .security(security_plugins)
        .create()
        .unwrap();

    let non_secure_participant = factory
        .create_participant(domain_id, QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();

    let start = Instant::now();
    loop {
        if secure_participant
            .get_discovered_participants()
            .unwrap()
            .len()
            == 2
            && non_secure_participant
                .get_discovered_participants()
                .unwrap()
                .len()
                == 2
        {
            break;
        }
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!("Participants not discovered within timeout");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    assert_eq!(
        secure_participant
            .get_discovered_participants()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        non_secure_participant
            .get_discovered_participants()
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn when_allow_unauthenticated_true_incompatible_plugins_participant_is_accepted() {
    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();

    let sec_config1 = ParticipantSecurityConfig {
        allow_unauthenticated_participants: true,
        ..Default::default()
    };
    let access1 = StubAccessControl {
        get_participant_security_config_fn: Some(Box::new(move |_| Ok(sec_config1.clone()))),
        ..Default::default()
    };
    let auth1 = StubAuthentication {
        validate_local_identity_fn: Some(Box::new(|_, _, candidate_guid| {
            let mut prefix = candidate_guid.prefix();
            prefix[11] = 1;
            dust_dds::security::plugins::authentication::ValidationResult::ValidationOk(
                dust_dds::security::plugins::authentication::ValidateLocalIdentityOut {
                    local_identity_handle: 1,
                    adjusted_participant_guid: dust_dds::transport::types::Guid::new(
                        prefix,
                        candidate_guid.entity_id(),
                    ),
                },
            )
        })),
        get_identity_token_fn: Some(Box::new(|_| {
            Ok(IdentityToken(DataHolder {
                class_id: "PluginA:1.0".to_string(),
                ..Default::default()
            }))
        })),
        ..Default::default()
    };
    let plugins1 = DdsSecurityPlugins {
        access_control_plugin: access1,
        authentication_plugin: auth1,
        cryptographic_plugin: (),
    };

    let sec_config2 = ParticipantSecurityConfig {
        allow_unauthenticated_participants: true,
        ..Default::default()
    };
    let access2 = StubAccessControl {
        get_participant_security_config_fn: Some(Box::new(move |_| Ok(sec_config2.clone()))),
        ..Default::default()
    };
    let auth2 = StubAuthentication {
        validate_local_identity_fn: Some(Box::new(|_, _, candidate_guid| {
            let mut prefix = candidate_guid.prefix();
            prefix[11] = 2;
            dust_dds::security::plugins::authentication::ValidationResult::ValidationOk(
                dust_dds::security::plugins::authentication::ValidateLocalIdentityOut {
                    local_identity_handle: 2,
                    adjusted_participant_guid: dust_dds::transport::types::Guid::new(
                        prefix,
                        candidate_guid.entity_id(),
                    ),
                },
            )
        })),
        get_identity_token_fn: Some(Box::new(|_| {
            Ok(IdentityToken(DataHolder {
                class_id: "PluginB:1.0".to_string(),
                ..Default::default()
            }))
        })),
        ..Default::default()
    };
    let plugins2 = DdsSecurityPlugins {
        access_control_plugin: access2,
        authentication_plugin: auth2,
        cryptographic_plugin: (),
    };

    let factory = DomainParticipantFactory::get_instance();
    let participant1 = factory
        .participant_builder(domain_id)
        .security(plugins1)
        .create()
        .unwrap();

    let participant2 = factory
        .participant_builder(domain_id)
        .security(plugins2)
        .create()
        .unwrap();

    let start = Instant::now();
    loop {
        if participant1.get_discovered_participants().unwrap().len() == 2
            && participant2.get_discovered_participants().unwrap().len() == 2
        {
            break;
        }
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!("Participants not discovered within timeout");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    assert_eq!(participant1.get_discovered_participants().unwrap().len(), 2);
    assert_eq!(participant2.get_discovered_participants().unwrap().len(), 2);
}

#[test]
fn when_security_enabled_dcps_participants_secure_topic_and_endpoints_are_created() {
    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();

    let security_plugins = DdsSecurityPlugins {
        access_control_plugin: StubAccessControl::default(),
        authentication_plugin: StubAuthentication::default(),
        cryptographic_plugin: (),
    };
    let factory = DomainParticipantFactory::get_instance();

    let participant = factory
        .participant_builder(domain_id)
        .security(security_plugins)
        .create()
        .unwrap();

    // Verify topic description lookup
    let topic_desc = participant
        .lookup_topicdescription(DCPS_PARTICIPANTS_SECURE)
        .unwrap()
        .expect("Topic description should exist");
    assert_eq!(
        topic_desc.get_type_name(),
        "ParticipantBuiltinTopicDataSecure"
    );
    assert_eq!(topic_desc.get_name(), DCPS_PARTICIPANTS_SECURE);

    // Verify built-in reader lookup on built-in subscriber
    let builtin_subscriber = participant.get_builtin_subscriber();
    let secure_reader = builtin_subscriber
        .lookup_datareader::<ParticipantBuiltinTopicDataSecure>(DCPS_PARTICIPANTS_SECURE)
        .unwrap();
    assert!(secure_reader.is_some());
    let secure_reader = secure_reader.unwrap();

    // Verify reader entity ID and QoS
    let reader_guid =
        dust_dds::transport::types::Guid::from(*secure_reader.get_instance_handle().as_ref());
    assert_eq!(
        reader_guid.entity_id(),
        ENTITYID_SPDP_RELIABLE_BUILTIN_PARTICIPANT_SECURE_READER
    );
    assert_eq!(
        secure_reader.get_qos().unwrap().reliability.kind,
        ReliabilityQosPolicyKind::Reliable
    );
}

#[test]
fn when_security_disabled_dcps_participants_secure_reader_is_not_created() {
    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();

    let factory = DomainParticipantFactory::get_instance();

    let participant = factory
        .create_participant(domain_id, QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();

    let builtin_subscriber = participant.get_builtin_subscriber();
    let secure_reader = builtin_subscriber
        .lookup_datareader::<ParticipantBuiltinTopicDataSecure>(DCPS_PARTICIPANTS_SECURE)
        .unwrap();
    assert!(secure_reader.is_none());
}

#[test]
fn participant_combines_auth_and_crypto_algorithm_info_on_discovery() {
    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();

    let sec_config = ParticipantSecurityConfig {
        algorithm_info: ParticipantSecurityAlgorithmInfo {
            digital_signature: ParticipantSecurityDigitalSignatureAlgorithmInfo {
                trust_chain: CryptoAlgorithmRequirements {
                    supported_mask: 1,
                    required_mask: 1,
                },
                message_auth: CryptoAlgorithmRequirements {
                    supported_mask: 1,
                    required_mask: 1,
                },
            },
            key_establishment: ParticipantSecurityKeyEstablishmentAlgorithmInfo {
                shared_secret: CryptoAlgorithmRequirements {
                    supported_mask: 2,
                    required_mask: 2,
                },
            },
            symmetric_cipher: ParticipantSecuritySymmetricCipherAlgorithmInfo {
                supported_mask: 8,
                builtin_endpoints_required_mask: 8,
                builtin_kx_endpoints_required_mask: 8,
                user_endpoints_default_required_mask: 8,
            },
        },
        ..Default::default()
    };

    let expected_digital_signature = ParticipantSecurityDigitalSignatureAlgorithmInfo {
        trust_chain: CryptoAlgorithmRequirements {
            supported_mask: 0x10,
            required_mask: 0x10,
        },
        message_auth: CryptoAlgorithmRequirements {
            supported_mask: 0x20,
            required_mask: 0x20,
        },
    };
    let expected_key_establishment = ParticipantSecurityKeyEstablishmentAlgorithmInfo {
        shared_secret: CryptoAlgorithmRequirements {
            supported_mask: 0x40,
            required_mask: 0x40,
        },
    };
    let expected_symmetric_cipher = sec_config.algorithm_info.symmetric_cipher;

    let make_participant = || {
        let sec_config = sec_config.clone();
        let auth = StubAuthentication {
            set_participant_security_config_fn: Some(Box::new(move |_, _| {
                Ok(ParticipantSecurityAlgorithmInfo {
                    digital_signature: expected_digital_signature,
                    key_establishment: expected_key_establishment,
                    // Auth plugin does not set symmetric_cipher; Crypto plugin provides it.
                    symmetric_cipher: ParticipantSecuritySymmetricCipherAlgorithmInfo {
                        supported_mask: 0,
                        builtin_endpoints_required_mask: 0,
                        builtin_kx_endpoints_required_mask: 0,
                        user_endpoints_default_required_mask: 0,
                    },
                })
            })),
            ..Default::default()
        };

        let access = StubAccessControl {
            get_participant_security_config_fn: Some(Box::new(move |_| Ok(sec_config.clone()))),
            ..Default::default()
        };

        DomainParticipantFactory::get_instance()
            .participant_builder(domain_id)
            .security(DdsSecurityPlugins {
                access_control_plugin: access,
                authentication_plugin: auth,
                cryptographic_plugin: (),
            })
            .create()
            .unwrap()
    };

    let participant1 = make_participant();
    let participant2 = make_participant();

    let start = Instant::now();
    loop {
        if participant1.get_discovered_participants().unwrap().len() == 2
            && participant2.get_discovered_participants().unwrap().len() == 2
        {
            break;
        }
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!("Participants not discovered within timeout");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    let discovered = participant2.get_discovered_participants().unwrap();
    let remote_handle = discovered
        .into_iter()
        .find(|h| h.as_ref() == participant1.get_instance_handle().as_ref())
        .expect("Participant 1 must be in discovered list of participant 2");
    let participant_data = participant2
        .get_discovered_participant_data(remote_handle)
        .unwrap();

    assert_eq!(
        participant_data.digital_signature(),
        &Some(expected_digital_signature)
    );
    assert_eq!(
        participant_data.key_establishment(),
        &Some(expected_key_establishment)
    );
    assert_eq!(
        participant_data.symmetric_cipher(),
        &Some(expected_symmetric_cipher)
    );
}

#[test]
fn when_allow_unauthenticated_false_incompatible_permissions_token_is_rejected() {
    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();

    let make_factory = |perm_class_id: &'static str, guid_suffix: u8| {
        let sec_config = ParticipantSecurityConfig {
            allow_unauthenticated_participants: false,
            ..Default::default()
        };
        let access = StubAccessControl {
            get_participant_security_config_fn: Some(Box::new(move |_| Ok(sec_config.clone()))),
            get_permissions_token_fn: Some(Box::new(move |_| {
                Ok(PermissionsToken(DataHolder {
                    class_id: perm_class_id.to_string(),
                    ..Default::default()
                }))
            })),
            ..Default::default()
        };
        let auth = StubAuthentication {
            validate_local_identity_fn: Some(Box::new(move |_, _, candidate_guid| {
                let mut prefix = candidate_guid.prefix();
                prefix[11] = guid_suffix;
                dust_dds::security::plugins::authentication::ValidationResult::ValidationOk(
                    dust_dds::security::plugins::authentication::ValidateLocalIdentityOut {
                        local_identity_handle: guid_suffix as u32,
                        adjusted_participant_guid: dust_dds::transport::types::Guid::new(
                            prefix,
                            candidate_guid.entity_id(),
                        ),
                    },
                )
            })),
            ..Default::default()
        };
        DomainParticipantFactory::get_instance()
            .participant_builder(domain_id)
            .security(DdsSecurityPlugins {
                access_control_plugin: access,
                authentication_plugin: auth,
                cryptographic_plugin: (),
            })
            .create()
            .unwrap()
    };

    let participant1 = make_factory("DDS:Access:Permissions:1.0", 1);
    let participant2 = make_factory("DDS:Access:Other:1.0", 2);

    std::thread::sleep(std::time::Duration::from_millis(500));

    assert_eq!(participant1.get_discovered_participants().unwrap().len(), 1);
    assert_eq!(participant2.get_discovered_participants().unwrap().len(), 1);
}

#[test]
fn when_allow_unauthenticated_false_incompatible_protection_info_is_rejected() {
    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();

    let make_factory = |is_discovery_protected: bool, guid_suffix: u8| {
        let sec_config = ParticipantSecurityConfig {
            allow_unauthenticated_participants: false,
            is_discovery_protected,
            ..Default::default()
        };
        let access = StubAccessControl {
            get_participant_security_config_fn: Some(Box::new(move |_| Ok(sec_config.clone()))),
            ..Default::default()
        };
        let auth = StubAuthentication {
            validate_local_identity_fn: Some(Box::new(move |_, _, candidate_guid| {
                let mut prefix = candidate_guid.prefix();
                prefix[11] = guid_suffix;
                dust_dds::security::plugins::authentication::ValidationResult::ValidationOk(
                    dust_dds::security::plugins::authentication::ValidateLocalIdentityOut {
                        local_identity_handle: guid_suffix as u32,
                        adjusted_participant_guid: dust_dds::transport::types::Guid::new(
                            prefix,
                            candidate_guid.entity_id(),
                        ),
                    },
                )
            })),
            ..Default::default()
        };
        DomainParticipantFactory::get_instance()
            .participant_builder(domain_id)
            .security(DdsSecurityPlugins {
                access_control_plugin: access,
                authentication_plugin: auth,
                cryptographic_plugin: (),
            })
            .create()
            .unwrap()
    };

    let participant1 = make_factory(true, 1);
    let participant2 = make_factory(false, 2);

    std::thread::sleep(std::time::Duration::from_millis(500));

    assert_eq!(participant1.get_discovered_participants().unwrap().len(), 1);
    assert_eq!(participant2.get_discovered_participants().unwrap().len(), 1);
}

#[test]
fn when_allow_unauthenticated_false_incompatible_crypto_algorithms_is_rejected() {
    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();

    let make_factory = |ds_mask: u32, guid_suffix: u8| {
        let sec_config = ParticipantSecurityConfig {
            allow_unauthenticated_participants: false,
            algorithm_info: ParticipantSecurityAlgorithmInfo {
                digital_signature: ParticipantSecurityDigitalSignatureAlgorithmInfo {
                    trust_chain: CryptoAlgorithmRequirements {
                        supported_mask: ds_mask,
                        required_mask: ds_mask,
                    },
                    message_auth: CryptoAlgorithmRequirements {
                        supported_mask: ds_mask,
                        required_mask: ds_mask,
                    },
                },
                ..Default::default()
            },
            ..Default::default()
        };
        let access = StubAccessControl {
            get_participant_security_config_fn: Some(Box::new(move |_| Ok(sec_config.clone()))),
            ..Default::default()
        };
        let auth = StubAuthentication {
            validate_local_identity_fn: Some(Box::new(move |_, _, candidate_guid| {
                let mut prefix = candidate_guid.prefix();
                prefix[11] = guid_suffix;
                dust_dds::security::plugins::authentication::ValidationResult::ValidationOk(
                    dust_dds::security::plugins::authentication::ValidateLocalIdentityOut {
                        local_identity_handle: guid_suffix as u32,
                        adjusted_participant_guid: dust_dds::transport::types::Guid::new(
                            prefix,
                            candidate_guid.entity_id(),
                        ),
                    },
                )
            })),
            ..Default::default()
        };
        DomainParticipantFactory::get_instance()
            .participant_builder(domain_id)
            .security(DdsSecurityPlugins {
                access_control_plugin: access,
                authentication_plugin: auth,
                cryptographic_plugin: (),
            })
            .create()
            .unwrap()
    };

    let participant1 = make_factory(1 << 0, 1);
    let participant2 = make_factory(1 << 2, 2);

    std::thread::sleep(std::time::Duration::from_millis(500));

    assert_eq!(participant1.get_discovered_participants().unwrap().len(), 1);
    assert_eq!(participant2.get_discovered_participants().unwrap().len(), 1);
}

#[test]
fn when_allow_unauthenticated_false_minor_version_difference_is_compatible() {
    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();

    let make_factory = |id_class_id: &'static str, guid_suffix: u8| {
        let sec_config = ParticipantSecurityConfig {
            allow_unauthenticated_participants: false,
            ..Default::default()
        };
        let access = StubAccessControl {
            get_participant_security_config_fn: Some(Box::new(move |_| Ok(sec_config.clone()))),
            ..Default::default()
        };
        let auth = StubAuthentication {
            validate_local_identity_fn: Some(Box::new(move |_, _, candidate_guid| {
                let mut prefix = candidate_guid.prefix();
                prefix[11] = guid_suffix;
                dust_dds::security::plugins::authentication::ValidationResult::ValidationOk(
                    dust_dds::security::plugins::authentication::ValidateLocalIdentityOut {
                        local_identity_handle: guid_suffix as u32,
                        adjusted_participant_guid: dust_dds::transport::types::Guid::new(
                            prefix,
                            candidate_guid.entity_id(),
                        ),
                    },
                )
            })),
            get_identity_token_fn: Some(Box::new(move |_| {
                Ok(IdentityToken(DataHolder {
                    class_id: id_class_id.to_string(),
                    ..Default::default()
                }))
            })),
            ..Default::default()
        };
        DomainParticipantFactory::get_instance()
            .participant_builder(domain_id)
            .security(DdsSecurityPlugins {
                access_control_plugin: access,
                authentication_plugin: auth,
                cryptographic_plugin: (),
            })
            .create()
            .unwrap()
    };

    let participant1 = make_factory("DDS:Auth:PKI-DH:1.0", 1);
    let participant2 = make_factory("DDS:Auth:PKI-DH:1.2", 2);

    let start = Instant::now();
    loop {
        if participant1.get_discovered_participants().unwrap().len() == 2
            && participant2.get_discovered_participants().unwrap().len() == 2
        {
            break;
        }
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!("Participants not discovered within timeout");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    assert_eq!(participant1.get_discovered_participants().unwrap().len(), 2);
    assert_eq!(participant2.get_discovered_participants().unwrap().len(), 2);
}

#[derive(Debug, PartialEq, dust_dds::infrastructure::type_support::DdsType)]
struct SecurityBehaviorTestMsg {
    id: i32,
}

#[test]
fn handshake_three_message_authentication_completes_and_matches_endpoints() {
    use dust_dds::security::{
        plugins::authentication::{
            BeginHandshakeReplyOut, BeginHandshakeRequestOut, ValidateLocalIdentityOut,
            ValidateRemoteIdentityOut, ValidationResult,
        },
        types::{AuthRequestMessageToken, HandshakeMessageToken},
    };
    use std::sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    };

    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();
    let factory = DomainParticipantFactory::get_instance();
    let p1_shared_secret_called = Arc::new(AtomicBool::new(false));
    let p2_shared_secret_called = Arc::new(AtomicBool::new(false));
    let p1_handshake_steps = Arc::new(AtomicUsize::new(0));
    let p2_handshake_steps = Arc::new(AtomicUsize::new(0));

    let participant1 = {
        let sec_config = ParticipantSecurityConfig {
            allow_unauthenticated_participants: false,
            ..Default::default()
        };
        let access = StubAccessControl {
            get_participant_security_config_fn: Some(Box::new(move |_| Ok(sec_config.clone()))),
            ..Default::default()
        };
        let p1_secret = p1_shared_secret_called.clone();
        let p1_steps = p1_handshake_steps.clone();
        let auth = StubAuthentication {
            validate_local_identity_fn: Some(Box::new(move |_, _, candidate_guid| {
                let mut prefix = candidate_guid.prefix();
                prefix[11] = 1;
                dust_dds::security::plugins::authentication::ValidationResult::ValidationOk(
                    ValidateLocalIdentityOut {
                        local_identity_handle: 1,
                        adjusted_participant_guid: dust_dds::transport::types::Guid::new(
                            prefix,
                            candidate_guid.entity_id(),
                        ),
                    },
                )
            })),
            validate_remote_identity_fn: Some(Box::new(move |_, _, _, _| {
                ValidationResult::ValidationPendingHandshakeRequest(ValidateRemoteIdentityOut {
                    remote_identity_handle: 101,
                    local_auth_request_token: AuthRequestMessageToken(DataHolder {
                        class_id: "DDS:Auth:PKI-DH:Req".to_string(),
                        ..Default::default()
                    }),
                })
            })),
            begin_handshake_request_fn: Some(Box::new(move |_, _, local_data| {
                assert!(!local_data.is_empty());
                ValidationResult::ValidationPendingHandshakeMessage(BeginHandshakeRequestOut {
                    handshake_handle: 1001,
                    handshake_message_token: HandshakeMessageToken(DataHolder {
                        class_id: "HandshakeMsg1".to_string(),
                        ..Default::default()
                    }),
                })
            })),
            process_handshake_fn: Some(Box::new({
                let p1_steps = p1_steps.clone();
                move |msg_in, _| {
                    assert_eq!(msg_in.0.class_id, "HandshakeMsg2");
                    p1_steps.fetch_add(1, Ordering::SeqCst);
                    ValidationResult::ValidationOkFinalMessage(Some(HandshakeMessageToken(
                        DataHolder {
                            class_id: "HandshakeMsg3".to_string(),
                            ..Default::default()
                        },
                    )))
                }
            })),
            get_shared_secret_fn: Some(Box::new(move |_| {
                p1_secret.store(true, Ordering::SeqCst);
                Ok(42)
            })),
            ..Default::default()
        };
        factory
            .participant_builder(domain_id)
            .security(DdsSecurityPlugins {
                access_control_plugin: access,
                authentication_plugin: auth,
                cryptographic_plugin: (),
            })
            .create()
            .unwrap()
    };

    let participant2 = {
        let sec_config = ParticipantSecurityConfig {
            allow_unauthenticated_participants: false,
            ..Default::default()
        };
        let access = StubAccessControl {
            get_participant_security_config_fn: Some(Box::new(move |_| Ok(sec_config.clone()))),
            ..Default::default()
        };
        let p2_secret = p2_shared_secret_called.clone();
        let p2_steps = p2_handshake_steps.clone();
        let auth = StubAuthentication {
            validate_local_identity_fn: Some(Box::new(move |_, _, candidate_guid| {
                let mut prefix = candidate_guid.prefix();
                prefix[11] = 2;
                dust_dds::security::plugins::authentication::ValidationResult::ValidationOk(
                    ValidateLocalIdentityOut {
                        local_identity_handle: 2,
                        adjusted_participant_guid: dust_dds::transport::types::Guid::new(
                            prefix,
                            candidate_guid.entity_id(),
                        ),
                    },
                )
            })),
            validate_remote_identity_fn: Some(Box::new(move |_, _, _, _| {
                ValidationResult::ValidationPendingHandshakeMessage(ValidateRemoteIdentityOut {
                    remote_identity_handle: 202,
                    local_auth_request_token: AuthRequestMessageToken::default(),
                })
            })),
            begin_handshake_reply_fn: Some(Box::new(move |msg_in, _, _, local_data| {
                assert_eq!(msg_in.0.class_id, "HandshakeMsg1");
                assert!(!local_data.is_empty());
                ValidationResult::ValidationPendingHandshakeMessage(BeginHandshakeReplyOut {
                    handshake_handle: 2002,
                    handshake_message_out: HandshakeMessageToken(DataHolder {
                        class_id: "HandshakeMsg2".to_string(),
                        ..Default::default()
                    }),
                })
            })),
            process_handshake_fn: Some(Box::new({
                let p2_steps = p2_steps.clone();
                move |msg_in, _| {
                    assert_eq!(msg_in.0.class_id, "HandshakeMsg3");
                    p2_steps.fetch_add(1, Ordering::SeqCst);
                    ValidationResult::ValidationOk(None)
                }
            })),
            get_shared_secret_fn: Some(Box::new(move |_| {
                p2_secret.store(true, Ordering::SeqCst);
                Ok(42)
            })),
            ..Default::default()
        };
        factory
            .participant_builder(domain_id)
            .security(DdsSecurityPlugins {
                access_control_plugin: access,
                authentication_plugin: auth,
                cryptographic_plugin: (),
            })
            .create()
            .unwrap()
    };

    let topic1 = participant1
        .create_topic::<SecurityBehaviorTestMsg>(
            "HandshakeTopic",
            "SecurityBehaviorTestMsg",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let publisher = participant1
        .create_publisher(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let writer = publisher
        .create_datawriter::<SecurityBehaviorTestMsg>(
            &topic1,
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();

    let topic2 = participant2
        .create_topic::<SecurityBehaviorTestMsg>(
            "HandshakeTopic",
            "SecurityBehaviorTestMsg",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let subscriber = participant2
        .create_subscriber(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let reader = subscriber
        .create_datareader::<SecurityBehaviorTestMsg>(
            &topic2,
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();

    let start = Instant::now();
    loop {
        if p1_shared_secret_called.load(Ordering::SeqCst)
            && p2_shared_secret_called.load(Ordering::SeqCst)
            && writer.get_matched_subscriptions().unwrap().len() == 1
            && reader.get_matched_publications().unwrap().len() == 1
        {
            break;
        }
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!(
                "3-message handshake / endpoint matching timed out: p1_secret={}, p2_secret={}, writer_matched={}, reader_matched={}",
                p1_shared_secret_called.load(Ordering::SeqCst),
                p2_shared_secret_called.load(Ordering::SeqCst),
                writer.get_matched_subscriptions().unwrap().len(),
                reader.get_matched_publications().unwrap().len(),
            );
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    assert!(p1_handshake_steps.load(Ordering::SeqCst) >= 1);
    assert!(p2_handshake_steps.load(Ordering::SeqCst) >= 1);
}

#[test]
fn when_allow_unauthenticated_false_handshake_failure_rejects_participant() {
    use dust_dds::security::{
        plugins::authentication::{
            BeginHandshakeRequestOut, ValidateLocalIdentityOut, ValidateRemoteIdentityOut,
            ValidationResult,
        },
        plugins::types::SecurityException,
        types::{AuthRequestMessageToken, HandshakeMessageToken},
    };
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };

    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();
    let factory = DomainParticipantFactory::get_instance();
    let p1_failed = Arc::new(AtomicBool::new(false));

    let participant1 = {
        let sec_config = ParticipantSecurityConfig {
            allow_unauthenticated_participants: false,
            ..Default::default()
        };
        let access = StubAccessControl {
            get_participant_security_config_fn: Some(Box::new(move |_| Ok(sec_config.clone()))),
            ..Default::default()
        };
        let p1_failed_clone = p1_failed.clone();
        let auth = StubAuthentication {
            validate_local_identity_fn: Some(Box::new(move |_, _, candidate_guid| {
                let mut prefix = candidate_guid.prefix();
                prefix[11] = 1;
                dust_dds::security::plugins::authentication::ValidationResult::ValidationOk(
                    ValidateLocalIdentityOut {
                        local_identity_handle: 1,
                        adjusted_participant_guid: dust_dds::transport::types::Guid::new(
                            prefix,
                            candidate_guid.entity_id(),
                        ),
                    },
                )
            })),
            validate_remote_identity_fn: Some(Box::new(move |_, _, _, _| {
                ValidationResult::ValidationPendingHandshakeRequest(ValidateRemoteIdentityOut {
                    remote_identity_handle: 101,
                    local_auth_request_token: AuthRequestMessageToken::default(),
                })
            })),
            begin_handshake_request_fn: Some(Box::new(move |_, _, _| {
                p1_failed_clone.store(true, Ordering::SeqCst);
                ValidationResult::ValidationFailed(SecurityException {
                    message: "Handshake rejected".to_string(),
                    code: 1,
                    minor_code: 0,
                })
            })),
            ..Default::default()
        };
        factory
            .participant_builder(domain_id)
            .security(DdsSecurityPlugins {
                access_control_plugin: access,
                authentication_plugin: auth,
                cryptographic_plugin: (),
            })
            .create()
            .unwrap()
    };

    let _participant2 = {
        let sec_config = ParticipantSecurityConfig {
            allow_unauthenticated_participants: false,
            ..Default::default()
        };
        let access = StubAccessControl {
            get_participant_security_config_fn: Some(Box::new(move |_| Ok(sec_config.clone()))),
            ..Default::default()
        };
        let auth = StubAuthentication {
            validate_local_identity_fn: Some(Box::new(move |_, _, candidate_guid| {
                let mut prefix = candidate_guid.prefix();
                prefix[11] = 2;
                dust_dds::security::plugins::authentication::ValidationResult::ValidationOk(
                    ValidateLocalIdentityOut {
                        local_identity_handle: 2,
                        adjusted_participant_guid: dust_dds::transport::types::Guid::new(
                            prefix,
                            candidate_guid.entity_id(),
                        ),
                    },
                )
            })),
            validate_remote_identity_fn: Some(Box::new(move |_, _, _, _| {
                ValidationResult::ValidationPendingHandshakeMessage(ValidateRemoteIdentityOut {
                    remote_identity_handle: 202,
                    local_auth_request_token: AuthRequestMessageToken::default(),
                })
            })),
            begin_handshake_request_fn: Some(Box::new(|_, _, _| {
                ValidationResult::ValidationPendingHandshakeMessage(BeginHandshakeRequestOut {
                    handshake_handle: 1,
                    handshake_message_token: HandshakeMessageToken::default(),
                })
            })),
            ..Default::default()
        };
        factory
            .participant_builder(domain_id)
            .security(DdsSecurityPlugins {
                access_control_plugin: access,
                authentication_plugin: auth,
                cryptographic_plugin: (),
            })
            .create()
            .unwrap()
    };

    let start = Instant::now();
    while !p1_failed.load(Ordering::SeqCst) {
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!("begin_handshake_request was not invoked within timeout");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    std::thread::sleep(std::time::Duration::from_millis(200));
    assert_eq!(participant1.get_discovered_participants().unwrap().len(), 1);
}

#[test]
fn when_allow_unauthenticated_true_handshake_failure_falls_back_to_unauthenticated() {
    use dust_dds::security::{
        plugins::authentication::{ValidateLocalIdentityOut, ValidationResult},
        plugins::types::SecurityException,
    };

    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();
    let factory = DomainParticipantFactory::get_instance();
    let participant1 = {
        let sec_config = ParticipantSecurityConfig {
            allow_unauthenticated_participants: true,
            ..Default::default()
        };
        let access = StubAccessControl {
            get_participant_security_config_fn: Some(Box::new(move |_| Ok(sec_config.clone()))),
            ..Default::default()
        };
        let auth = StubAuthentication {
            validate_local_identity_fn: Some(Box::new(move |_, _, candidate_guid| {
                let mut prefix = candidate_guid.prefix();
                prefix[11] = 1;
                dust_dds::security::plugins::authentication::ValidationResult::ValidationOk(
                    ValidateLocalIdentityOut {
                        local_identity_handle: 1,
                        adjusted_participant_guid: dust_dds::transport::types::Guid::new(
                            prefix,
                            candidate_guid.entity_id(),
                        ),
                    },
                )
            })),
            validate_remote_identity_fn: Some(Box::new(|_, _, _, _| {
                ValidationResult::ValidationFailed(SecurityException {
                    message: "Remote auth failed".to_string(),
                    code: 1,
                    minor_code: 0,
                })
            })),
            ..Default::default()
        };
        factory
            .participant_builder(domain_id)
            .security(DdsSecurityPlugins {
                access_control_plugin: access,
                authentication_plugin: auth,
                cryptographic_plugin: (),
            })
            .create()
            .unwrap()
    };

    let participant2 = {
        let sec_config = ParticipantSecurityConfig {
            allow_unauthenticated_participants: true,
            ..Default::default()
        };
        let access = StubAccessControl {
            get_participant_security_config_fn: Some(Box::new(move |_| Ok(sec_config.clone()))),
            ..Default::default()
        };
        let auth = StubAuthentication {
            validate_local_identity_fn: Some(Box::new(move |_, _, candidate_guid| {
                let mut prefix = candidate_guid.prefix();
                prefix[11] = 2;
                dust_dds::security::plugins::authentication::ValidationResult::ValidationOk(
                    ValidateLocalIdentityOut {
                        local_identity_handle: 2,
                        adjusted_participant_guid: dust_dds::transport::types::Guid::new(
                            prefix,
                            candidate_guid.entity_id(),
                        ),
                    },
                )
            })),
            ..Default::default()
        };
        factory
            .participant_builder(domain_id)
            .security(DdsSecurityPlugins {
                access_control_plugin: access,
                authentication_plugin: auth,
                cryptographic_plugin: (),
            })
            .create()
            .unwrap()
    };

    let topic1 = participant1
        .create_topic::<SecurityBehaviorTestMsg>(
            "UnauthFallbackTopic",
            "SecurityBehaviorTestMsg",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let publisher = participant1
        .create_publisher(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let writer = publisher
        .create_datawriter::<SecurityBehaviorTestMsg>(
            &topic1,
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();

    let topic2 = participant2
        .create_topic::<SecurityBehaviorTestMsg>(
            "UnauthFallbackTopic",
            "SecurityBehaviorTestMsg",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let subscriber = participant2
        .create_subscriber(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let reader = subscriber
        .create_datareader::<SecurityBehaviorTestMsg>(
            &topic2,
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();

    let start = Instant::now();
    loop {
        if participant1.get_discovered_participants().unwrap().len() == 2
            && writer.get_matched_subscriptions().unwrap().len() == 1
            && reader.get_matched_publications().unwrap().len() == 1
        {
            break;
        }
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!("Unauthenticated fallback matching timed out");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    assert_eq!(participant1.get_discovered_participants().unwrap().len(), 2);
}

#[test]
fn handshake_pending_retry_recovers_and_authenticates() {
    use dust_dds::security::{
        plugins::authentication::{
            ValidateLocalIdentityOut, ValidateRemoteIdentityOut, ValidationResult,
        },
        types::AuthRequestMessageToken,
    };
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();
    let factory = DomainParticipantFactory::get_instance();
    let attempts = Arc::new(AtomicUsize::new(0));

    let participant1 = {
        let sec_config = ParticipantSecurityConfig {
            allow_unauthenticated_participants: false,
            ..Default::default()
        };
        let access = StubAccessControl {
            get_participant_security_config_fn: Some(Box::new(move |_| Ok(sec_config.clone()))),
            ..Default::default()
        };
        let attempts_clone = attempts.clone();
        let auth = StubAuthentication {
            validate_local_identity_fn: Some(Box::new(move |_, _, candidate_guid| {
                let mut prefix = candidate_guid.prefix();
                prefix[11] = 1;
                dust_dds::security::plugins::authentication::ValidationResult::ValidationOk(
                    ValidateLocalIdentityOut {
                        local_identity_handle: 1,
                        adjusted_participant_guid: dust_dds::transport::types::Guid::new(
                            prefix,
                            candidate_guid.entity_id(),
                        ),
                    },
                )
            })),
            validate_remote_identity_fn: Some(Box::new(move |_, _, _, _| {
                if attempts_clone.fetch_add(1, Ordering::SeqCst) == 0 {
                    ValidationResult::ValidationPendingRetry
                } else {
                    ValidationResult::ValidationOk(ValidateRemoteIdentityOut {
                        remote_identity_handle: 101,
                        local_auth_request_token: AuthRequestMessageToken::default(),
                    })
                }
            })),
            ..Default::default()
        };
        factory
            .participant_builder(domain_id)
            .security(DdsSecurityPlugins {
                access_control_plugin: access,
                authentication_plugin: auth,
                cryptographic_plugin: (),
            })
            .create()
            .unwrap()
    };

    let participant2 = {
        let sec_config = ParticipantSecurityConfig {
            allow_unauthenticated_participants: false,
            ..Default::default()
        };
        let access = StubAccessControl {
            get_participant_security_config_fn: Some(Box::new(move |_| Ok(sec_config.clone()))),
            ..Default::default()
        };
        let auth = StubAuthentication {
            validate_local_identity_fn: Some(Box::new(move |_, _, candidate_guid| {
                let mut prefix = candidate_guid.prefix();
                prefix[11] = 2;
                dust_dds::security::plugins::authentication::ValidationResult::ValidationOk(
                    ValidateLocalIdentityOut {
                        local_identity_handle: 2,
                        adjusted_participant_guid: dust_dds::transport::types::Guid::new(
                            prefix,
                            candidate_guid.entity_id(),
                        ),
                    },
                )
            })),
            ..Default::default()
        };
        factory
            .participant_builder(domain_id)
            .security(DdsSecurityPlugins {
                access_control_plugin: access,
                authentication_plugin: auth,
                cryptographic_plugin: (),
            })
            .create()
            .unwrap()
    };

    let topic1 = participant1
        .create_topic::<SecurityBehaviorTestMsg>(
            "RetryTopic",
            "SecurityBehaviorTestMsg",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let publisher = participant1
        .create_publisher(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let writer = publisher
        .create_datawriter::<SecurityBehaviorTestMsg>(
            &topic1,
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();

    let topic2 = participant2
        .create_topic::<SecurityBehaviorTestMsg>(
            "RetryTopic",
            "SecurityBehaviorTestMsg",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let subscriber = participant2
        .create_subscriber(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let reader = subscriber
        .create_datareader::<SecurityBehaviorTestMsg>(
            &topic2,
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();

    let start = Instant::now();
    loop {
        if attempts.load(Ordering::SeqCst) >= 2
            && writer.get_matched_subscriptions().unwrap().len() == 1
            && reader.get_matched_publications().unwrap().len() == 1
        {
            break;
        }
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!("PendingRetry recovery timed out");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    assert!(attempts.load(Ordering::SeqCst) >= 2);
}

#[test]
fn create_topic_when_check_create_topic_returns_error_should_fail() {
    let access = StubAccessControl {
        check_create_topic_fn: Some(Box::new(|_, _, _, _| Err(SecurityException::default()))),
        ..Default::default()
    };

    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();
    let security_plugins = DdsSecurityPlugins {
        access_control_plugin: access,
        authentication_plugin: StubAuthentication::default(),
        cryptographic_plugin: (),
    };

    let participant = DomainParticipantFactory::get_instance()
        .participant_builder(domain_id)
        .security(security_plugins)
        .create()
        .unwrap();

    assert!(matches!(
        participant.create_topic::<SecurityBehaviorTestMsg>(
            "DeniedTopic",
            "SecurityBehaviorTestMsg",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        ),
        Err(DdsError::NotAllowedBySecurity)
    ));
}

#[test]
fn create_datawriter_when_check_create_datawriter_returns_error_should_fail() {
    let access = StubAccessControl {
        check_create_datawriter_fn: Some(Box::new(|_, _, _, _, _, _| {
            Err(SecurityException::default())
        })),
        ..Default::default()
    };

    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();
    let security_plugins = DdsSecurityPlugins {
        access_control_plugin: access,
        authentication_plugin: StubAuthentication::default(),
        cryptographic_plugin: (),
    };

    let participant = DomainParticipantFactory::get_instance()
        .participant_builder(domain_id)
        .security(security_plugins)
        .create()
        .unwrap();

    let topic = participant
        .create_topic::<SecurityBehaviorTestMsg>(
            "AllowedTopic",
            "SecurityBehaviorTestMsg",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let publisher = participant
        .create_publisher(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();

    assert!(matches!(
        publisher.create_datawriter::<SecurityBehaviorTestMsg>(
            &topic,
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        ),
        Err(DdsError::NotAllowedBySecurity)
    ));
}

#[test]
fn create_datareader_when_check_create_datareader_returns_error_should_fail() {
    let access = StubAccessControl {
        check_create_datareader_fn: Some(Box::new(|_, _, _, _, _, _| {
            Err(SecurityException::default())
        })),
        ..Default::default()
    };

    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();
    let security_plugins = DdsSecurityPlugins {
        access_control_plugin: access,
        authentication_plugin: StubAuthentication::default(),
        cryptographic_plugin: (),
    };

    let participant = DomainParticipantFactory::get_instance()
        .participant_builder(domain_id)
        .security(security_plugins)
        .create()
        .unwrap();

    let topic = participant
        .create_topic::<SecurityBehaviorTestMsg>(
            "AllowedTopic",
            "SecurityBehaviorTestMsg",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let subscriber = participant
        .create_subscriber(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();

    assert!(matches!(
        subscriber.create_datareader::<SecurityBehaviorTestMsg>(
            &topic,
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        ),
        Err(DdsError::NotAllowedBySecurity)
    ));
}

#[test]
fn endpoint_discovery_routing_and_protection_info_follow_endpoint_security_config() {
    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();

    let protected_endpoint_config = EndpointSecurityConfig {
        parent: TopicSecurityConfig {
            is_read_protected: true,
            is_write_protected: true,
            is_discovery_protected: true,
            is_liveliness_protected: false,
        },
        is_submessage_protected: true,
        is_payload_protected: true,
        is_key_protected: false,
        plugin_endpoint_attributes: 0x05,
        ac_endpoint_properties: vec![],
        algorithm_info: EndpointSecurityAlgorithmInfo {
            symmetric_cipher: EndpointSecuritySymmetricCipherAlgorithmInfo {
                required_mask: 0x03,
                supported_mask: 0x07,
            },
        },
    };
    let unprotected_endpoint_config = EndpointSecurityConfig {
        parent: TopicSecurityConfig {
            is_read_protected: false,
            is_write_protected: false,
            is_discovery_protected: false,
            is_liveliness_protected: false,
        },
        is_submessage_protected: false,
        is_payload_protected: false,
        is_key_protected: false,
        plugin_endpoint_attributes: 0,
        ac_endpoint_properties: vec![],
        algorithm_info: EndpointSecurityAlgorithmInfo::default(),
    };

    let make_security_plugins = || {
        let prot_w = protected_endpoint_config.clone();
        let unprot_w = unprotected_endpoint_config.clone();
        let prot_r = protected_endpoint_config.clone();
        let unprot_r = unprotected_endpoint_config.clone();

        let access = StubAccessControl {
            // Set participant is_discovery_protected = false to prove endpoint config drives routing.
            get_participant_security_config_fn: Some(Box::new(|_| {
                Ok(ParticipantSecurityConfig {
                    allow_unauthenticated_participants: false,
                    is_access_protected: true,
                    is_discovery_protected: false,
                    ..Default::default()
                })
            })),
            get_datawriter_security_config_fn: Some(Box::new(move |_, topic_name, _, _| {
                if topic_name == "SecureDiscoveryTopic" {
                    Ok(prot_w.clone())
                } else {
                    Ok(unprot_w.clone())
                }
            })),
            get_datareader_security_config_fn: Some(Box::new(move |_, topic_name, _, _| {
                if topic_name == "SecureDiscoveryTopic" {
                    Ok(prot_r.clone())
                } else {
                    Ok(unprot_r.clone())
                }
            })),
            ..Default::default()
        };

        DdsSecurityPlugins {
            access_control_plugin: access,
            authentication_plugin: StubAuthentication::default(),
            cryptographic_plugin: (),
        }
    };

    let factory = DomainParticipantFactory::get_instance();
    let participant1 = factory
        .participant_builder(domain_id)
        .security(make_security_plugins())
        .create()
        .unwrap();
    let participant2 = factory
        .participant_builder(domain_id)
        .security(make_security_plugins())
        .create()
        .unwrap();

    let secure_topic1 = participant1
        .create_topic::<SecurityBehaviorTestMsg>(
            "SecureDiscoveryTopic",
            "SecurityBehaviorTestMsg",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let plain_topic1 = participant1
        .create_topic::<SecurityBehaviorTestMsg>(
            "PlainDiscoveryTopic",
            "SecurityBehaviorTestMsg",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let publisher1 = participant1
        .create_publisher(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let _secure_writer = publisher1
        .create_datawriter::<SecurityBehaviorTestMsg>(
            &secure_topic1,
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let _plain_writer = publisher1
        .create_datawriter::<SecurityBehaviorTestMsg>(
            &plain_topic1,
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();

    let subscriber1 = participant1
        .create_subscriber(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let _secure_reader = subscriber1
        .create_datareader::<SecurityBehaviorTestMsg>(
            &secure_topic1,
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let _plain_reader = subscriber1
        .create_datareader::<SecurityBehaviorTestMsg>(
            &plain_topic1,
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();

    let builtin_sub2 = participant2.get_builtin_subscriber();
    let pub_reader = builtin_sub2
        .lookup_datareader::<PublicationBuiltinTopicData>(DCPS_PUBLICATION)
        .unwrap()
        .unwrap();
    let pub_secure_reader = builtin_sub2
        .lookup_datareader::<PublicationBuiltinTopicDataSecure>(DCPS_PUBLICATIONS_SECURE)
        .unwrap()
        .unwrap();
    let sub_reader = builtin_sub2
        .lookup_datareader::<SubscriptionBuiltinTopicData>(DCPS_SUBSCRIPTION)
        .unwrap()
        .unwrap();
    let sub_secure_reader = builtin_sub2
        .lookup_datareader::<SubscriptionBuiltinTopicDataSecure>(DCPS_SUBSCRIPTIONS_SECURE)
        .unwrap()
        .unwrap();

    let expected_protection_info = EndpointSecurityProtectionInfo::from(&protected_endpoint_config);
    let expected_cipher = EndpointSecuritySymmetricCipherAlgorithmInfo {
        required_mask: 0x03,
        supported_mask: 0,
    };

    let start = Instant::now();
    loop {
        let plain_pubs = pub_reader
            .read(10, ANY_SAMPLE_STATE, ANY_VIEW_STATE, ANY_INSTANCE_STATE)
            .unwrap_or_default();
        let secure_pubs = pub_secure_reader
            .read(10, ANY_SAMPLE_STATE, ANY_VIEW_STATE, ANY_INSTANCE_STATE)
            .unwrap_or_default();
        let plain_subs = sub_reader
            .read(10, ANY_SAMPLE_STATE, ANY_VIEW_STATE, ANY_INSTANCE_STATE)
            .unwrap_or_default();
        let secure_subs = sub_secure_reader
            .read(10, ANY_SAMPLE_STATE, ANY_VIEW_STATE, ANY_INSTANCE_STATE)
            .unwrap_or_default();

        let has_plain_pub = plain_pubs.iter().any(|s| {
            s.data
                .as_ref()
                .is_some_and(|d| d.topic_name() == "PlainDiscoveryTopic")
        });
        let has_secure_pub = secure_pubs.iter().any(|s| {
            s.data.as_ref().is_some_and(|d| {
                let base = d.base_type();
                base.topic_name() == "SecureDiscoveryTopic"
                    && *base.protection_info() == expected_protection_info
                    && *base.symmetric_cipher() == expected_cipher
            })
        });
        let has_plain_sub = plain_subs.iter().any(|s| {
            s.data
                .as_ref()
                .is_some_and(|d| d.topic_name() == "PlainDiscoveryTopic")
        });
        let has_secure_sub = secure_subs.iter().any(|s| {
            s.data.as_ref().is_some_and(|d| {
                let base = d.base_type();
                base.topic_name() == "SecureDiscoveryTopic"
                    && *base.protection_info() == expected_protection_info
                    && *base.symmetric_cipher() == expected_cipher
            })
        });

        let leaked_secure_pub_to_plain = plain_pubs.iter().any(|s| {
            s.data
                .as_ref()
                .is_some_and(|d| d.topic_name() == "SecureDiscoveryTopic")
        });
        let leaked_secure_sub_to_plain = plain_subs.iter().any(|s| {
            s.data
                .as_ref()
                .is_some_and(|d| d.topic_name() == "SecureDiscoveryTopic")
        });
        assert!(!leaked_secure_pub_to_plain);
        assert!(!leaked_secure_sub_to_plain);

        if has_plain_pub && has_secure_pub && has_plain_sub && has_secure_sub {
            break;
        }
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!("Endpoint discovery routing test timed out");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}
