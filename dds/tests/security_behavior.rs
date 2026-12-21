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

#[test]
fn unauthenticated_non_secure_remote_participant_does_not_invoke_access_control() {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };

    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();
    let factory = DomainParticipantFactory::get_instance();
    let validate_remote_called = Arc::new(AtomicBool::new(false));
    let check_remote_called = Arc::new(AtomicBool::new(false));

    let v_flag = validate_remote_called.clone();
    let c_flag = check_remote_called.clone();
    let access = StubAccessControl {
        get_participant_security_config_fn: Some(Box::new(|_| {
            Ok(ParticipantSecurityConfig {
                allow_unauthenticated_participants: true,
                is_access_protected: true,
                ..Default::default()
            })
        })),
        validate_remote_permissions_fn: Some(Box::new(move |_, _| {
            v_flag.store(true, Ordering::SeqCst);
            Ok(1)
        })),
        check_remote_participant_fn: Some(Box::new(move |_, _, _| {
            c_flag.store(true, Ordering::SeqCst);
            Ok(())
        })),
        ..Default::default()
    };

    let participant1 = factory
        .participant_builder(domain_id)
        .security(DdsSecurityPlugins {
            access_control_plugin: access,
            authentication_plugin: StubAuthentication::default(),
            cryptographic_plugin: (),
        })
        .create()
        .unwrap();
    let participant2 = factory
        .create_participant(domain_id, QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();

    let topic1 = participant1
        .create_topic::<SecurityBehaviorTestMsg>(
            "UnauthNoSecTopic",
            "SecurityBehaviorTestMsg",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let pub1 = participant1
        .create_publisher(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let writer1 = pub1
        .create_datawriter::<SecurityBehaviorTestMsg>(
            &topic1,
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();

    let topic2 = participant2
        .create_topic::<SecurityBehaviorTestMsg>(
            "UnauthNoSecTopic",
            "SecurityBehaviorTestMsg",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let sub2 = participant2
        .create_subscriber(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let reader2 = sub2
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
            && writer1.get_matched_subscriptions().unwrap().len() == 1
            && reader2.get_matched_publications().unwrap().len() == 1
        {
            break;
        }
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!("Unauthenticated non-secure participant matching timed out");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    assert!(!validate_remote_called.load(Ordering::SeqCst));
    assert!(!check_remote_called.load(Ordering::SeqCst));
}

#[test]
fn unauthenticated_failed_auth_remote_participant_does_not_invoke_access_control() {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };

    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();
    let factory = DomainParticipantFactory::get_instance();
    let validate_remote_called = Arc::new(AtomicBool::new(false));
    let check_remote_called = Arc::new(AtomicBool::new(false));

    let v_flag = validate_remote_called.clone();
    let c_flag = check_remote_called.clone();
    let access1 = StubAccessControl {
        get_participant_security_config_fn: Some(Box::new(|_| {
            Ok(ParticipantSecurityConfig {
                allow_unauthenticated_participants: true,
                is_access_protected: true,
                ..Default::default()
            })
        })),
        validate_remote_permissions_fn: Some(Box::new(move |_, _| {
            v_flag.store(true, Ordering::SeqCst);
            Ok(1)
        })),
        check_remote_participant_fn: Some(Box::new(move |_, _, _| {
            c_flag.store(true, Ordering::SeqCst);
            Ok(())
        })),
        ..Default::default()
    };
    let auth1 = StubAuthentication {
        validate_remote_identity_fn: Some(Box::new(|_, _, _, _| {
            ValidationResult::ValidationFailed(SecurityException::default())
        })),
        ..Default::default()
    };

    let participant1 = factory
        .participant_builder(domain_id)
        .security(DdsSecurityPlugins {
            access_control_plugin: access1,
            authentication_plugin: auth1,
            cryptographic_plugin: (),
        })
        .create()
        .unwrap();
    let participant2 = factory
        .participant_builder(domain_id)
        .security(DdsSecurityPlugins {
            access_control_plugin: StubAccessControl {
                get_participant_security_config_fn: Some(Box::new(|_| {
                    Ok(ParticipantSecurityConfig {
                        allow_unauthenticated_participants: true,
                        is_access_protected: true,
                        ..Default::default()
                    })
                })),
                ..Default::default()
            },
            authentication_plugin: StubAuthentication::default(),
            cryptographic_plugin: (),
        })
        .create()
        .unwrap();

    let topic1 = participant1
        .create_topic::<SecurityBehaviorTestMsg>(
            "UnauthFailedAuthTopic",
            "SecurityBehaviorTestMsg",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let pub1 = participant1
        .create_publisher(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let writer1 = pub1
        .create_datawriter::<SecurityBehaviorTestMsg>(
            &topic1,
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();

    let topic2 = participant2
        .create_topic::<SecurityBehaviorTestMsg>(
            "UnauthFailedAuthTopic",
            "SecurityBehaviorTestMsg",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let sub2 = participant2
        .create_subscriber(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let reader2 = sub2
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
            && writer1.get_matched_subscriptions().unwrap().len() == 1
            && reader2.get_matched_publications().unwrap().len() == 1
        {
            break;
        }
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!("Unauthenticated failed-auth participant matching timed out");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    assert!(!validate_remote_called.load(Ordering::SeqCst));
    assert!(!check_remote_called.load(Ordering::SeqCst));
}

#[test]
fn remote_access_control_succeeds_when_is_access_protected_true() {
    use dust_dds::security::{
        plugins::authentication::{
            BeginHandshakeReplyOut, BeginHandshakeRequestOut, ValidateLocalIdentityOut,
            ValidateRemoteIdentityOut,
        },
        types::{AuthRequestMessageToken, AuthenticatedPeerCredentialToken, HandshakeMessageToken},
    };
    use std::sync::{Arc, Mutex};

    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();
    let factory = DomainParticipantFactory::get_instance();

    let captured_validate = Arc::new(Mutex::new(
        None::<(PermissionsToken, AuthenticatedPeerCredentialToken)>,
    ));
    let captured_check = Arc::new(Mutex::new(None::<(u32, i32)>));

    let local_perm_token = PermissionsToken(DataHolder {
        class_id: "DDS:Access:Permissions:1.0".to_string(),
        properties: vec![],
        binary_properties: vec![dust_dds::security::types::BinaryProperty {
            name: "subject".to_string(),
            value: b"Local1".to_vec(),
            propagate: true,
        }],
    });
    let expected_remote_perm_token = PermissionsToken(DataHolder {
        class_id: "DDS:Access:Permissions:1.0".to_string(),
        properties: vec![],
        binary_properties: vec![dust_dds::security::types::BinaryProperty {
            name: "subject".to_string(),
            value: b"Remote2".to_vec(),
            propagate: true,
        }],
    });
    let expected_peer_cred_token = AuthenticatedPeerCredentialToken(DataHolder {
        class_id: "DDS:Auth:PeerCred:Remote2".to_string(),
        properties: vec![],
        binary_properties: vec![],
    });

    let participant1 = {
        let cap_v = captured_validate.clone();
        let cap_c = captured_check.clone();
        let peer_cred = expected_peer_cred_token.clone();
        let p1_perm = local_perm_token.clone();

        let access = StubAccessControl {
            get_permissions_token_fn: Some(Box::new(move |_| Ok(p1_perm.clone()))),
            get_participant_security_config_fn: Some(Box::new(|_| {
                Ok(ParticipantSecurityConfig {
                    allow_unauthenticated_participants: false,
                    is_access_protected: true,
                    ..Default::default()
                })
            })),
            validate_remote_permissions_fn: Some(Box::new(move |perm_tok, cred_tok| {
                *cap_v.lock().unwrap() = Some((perm_tok, cred_tok));
                Ok(42)
            })),
            check_remote_participant_fn: Some(Box::new(move |handle, dom_id, _| {
                *cap_c.lock().unwrap() = Some((*handle, dom_id));
                Ok(())
            })),
            ..Default::default()
        };

        let auth = StubAuthentication {
            validate_local_identity_fn: Some(Box::new(|_, _, candidate_guid| {
                let mut prefix = candidate_guid.prefix();
                prefix[11] = 1;
                ValidationResult::ValidationOk(ValidateLocalIdentityOut {
                    local_identity_handle: 1,
                    adjusted_participant_guid: dust_dds::transport::types::Guid::new(
                        prefix,
                        candidate_guid.entity_id(),
                    ),
                })
            })),
            validate_remote_identity_fn: Some(Box::new(|_, _, _, _| {
                ValidationResult::ValidationPendingHandshakeRequest(ValidateRemoteIdentityOut {
                    remote_identity_handle: 101,
                    local_auth_request_token: AuthRequestMessageToken::default(),
                })
            })),
            begin_handshake_request_fn: Some(Box::new(|_, _, _| {
                ValidationResult::ValidationPendingHandshakeMessage(BeginHandshakeRequestOut {
                    handshake_handle: 10,
                    handshake_message_token: HandshakeMessageToken(DataHolder {
                        class_id: "HS:Req".to_string(),
                        properties: vec![],
                        binary_properties: vec![],
                    }),
                })
            })),
            process_handshake_fn: Some(Box::new(|_, _| {
                ValidationResult::ValidationOkFinalMessage(Some(HandshakeMessageToken(
                    DataHolder {
                        class_id: "HS:Final".to_string(),
                        properties: vec![],
                        binary_properties: vec![],
                    },
                )))
            })),
            get_authenticated_peer_credential_token_fn: Some(Box::new(move |_| {
                Ok(peer_cred.clone())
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
        let remote_perm = expected_remote_perm_token.clone();
        let access = StubAccessControl {
            get_permissions_token_fn: Some(Box::new(move |_| Ok(remote_perm.clone()))),
            get_participant_security_config_fn: Some(Box::new(|_| {
                Ok(ParticipantSecurityConfig {
                    allow_unauthenticated_participants: false,
                    is_access_protected: true,
                    ..Default::default()
                })
            })),
            ..Default::default()
        };
        let auth = StubAuthentication {
            validate_local_identity_fn: Some(Box::new(|_, _, candidate_guid| {
                let mut prefix = candidate_guid.prefix();
                prefix[11] = 2;
                ValidationResult::ValidationOk(ValidateLocalIdentityOut {
                    local_identity_handle: 2,
                    adjusted_participant_guid: dust_dds::transport::types::Guid::new(
                        prefix,
                        candidate_guid.entity_id(),
                    ),
                })
            })),
            validate_remote_identity_fn: Some(Box::new(|_, _, _, _| {
                ValidationResult::ValidationPendingHandshakeMessage(ValidateRemoteIdentityOut {
                    remote_identity_handle: 202,
                    local_auth_request_token: AuthRequestMessageToken::default(),
                })
            })),
            begin_handshake_reply_fn: Some(Box::new(|_, _, _, _| {
                ValidationResult::ValidationPendingHandshakeMessage(BeginHandshakeReplyOut {
                    handshake_handle: 20,
                    handshake_message_out: HandshakeMessageToken(DataHolder {
                        class_id: "HS:Reply".to_string(),
                        properties: vec![],
                        binary_properties: vec![],
                    }),
                })
            })),
            process_handshake_fn: Some(Box::new(|_, _| ValidationResult::ValidationOk(None))),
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

    let builtin_sub1 = participant1.get_builtin_subscriber();
    let secure_reader1 = builtin_sub1
        .lookup_datareader::<ParticipantBuiltinTopicDataSecure>(DCPS_PARTICIPANTS_SECURE)
        .unwrap()
        .unwrap();

    let start = Instant::now();
    loop {
        let samples = secure_reader1
            .read(10, ANY_SAMPLE_STATE, ANY_VIEW_STATE, ANY_INSTANCE_STATE)
            .unwrap_or_default();
        if !samples.is_empty() && captured_check.lock().unwrap().is_some() {
            break;
        }
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!("Remote access control authorization timed out");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    let (perm_tok, cred_tok) = captured_validate
        .lock()
        .unwrap()
        .clone()
        .expect("validate_remote_permissions should have been called");
    assert_eq!(perm_tok.0.class_id, expected_remote_perm_token.0.class_id);
    assert_eq!(perm_tok.0.binary_properties.len(), 1);
    assert_eq!(perm_tok.0.binary_properties[0].name, "subject");
    assert_eq!(perm_tok.0.binary_properties[0].value, b"Remote2");
    assert_eq!(cred_tok, expected_peer_cred_token);
    assert_eq!(*captured_check.lock().unwrap(), Some((42, domain_id)));
}

#[test]
fn remote_participant_ignored_when_get_authenticated_peer_credential_token_fails_and_access_protected()
 {
    use dust_dds::security::{
        plugins::authentication::{
            BeginHandshakeReplyOut, BeginHandshakeRequestOut, ValidateLocalIdentityOut,
            ValidateRemoteIdentityOut,
        },
        types::{AuthRequestMessageToken, HandshakeMessageToken},
    };
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };

    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();
    let factory = DomainParticipantFactory::get_instance();
    let cred_called = Arc::new(AtomicBool::new(false));
    let validate_called = Arc::new(AtomicBool::new(false));
    let check_called = Arc::new(AtomicBool::new(false));

    let participant1 = {
        let cred_flag = cred_called.clone();
        let val_flag = validate_called.clone();
        let chk_flag = check_called.clone();

        let access = StubAccessControl {
            get_participant_security_config_fn: Some(Box::new(|_| {
                Ok(ParticipantSecurityConfig {
                    allow_unauthenticated_participants: true,
                    is_access_protected: true,
                    ..Default::default()
                })
            })),
            validate_remote_permissions_fn: Some(Box::new(move |_, _| {
                val_flag.store(true, Ordering::SeqCst);
                Ok(1)
            })),
            check_remote_participant_fn: Some(Box::new(move |_, _, _| {
                chk_flag.store(true, Ordering::SeqCst);
                Ok(())
            })),
            ..Default::default()
        };

        let auth = StubAuthentication {
            validate_local_identity_fn: Some(Box::new(|_, _, candidate_guid| {
                let mut prefix = candidate_guid.prefix();
                prefix[11] = 1;
                ValidationResult::ValidationOk(ValidateLocalIdentityOut {
                    local_identity_handle: 1,
                    adjusted_participant_guid: dust_dds::transport::types::Guid::new(
                        prefix,
                        candidate_guid.entity_id(),
                    ),
                })
            })),
            validate_remote_identity_fn: Some(Box::new(|_, _, _, _| {
                ValidationResult::ValidationPendingHandshakeRequest(ValidateRemoteIdentityOut {
                    remote_identity_handle: 101,
                    local_auth_request_token: AuthRequestMessageToken::default(),
                })
            })),
            begin_handshake_request_fn: Some(Box::new(|_, _, _| {
                ValidationResult::ValidationPendingHandshakeMessage(BeginHandshakeRequestOut {
                    handshake_handle: 10,
                    handshake_message_token: HandshakeMessageToken(DataHolder {
                        class_id: "HS:Req".to_string(),
                        properties: vec![],
                        binary_properties: vec![],
                    }),
                })
            })),
            process_handshake_fn: Some(Box::new(|_, _| ValidationResult::ValidationOk(None))),
            get_authenticated_peer_credential_token_fn: Some(Box::new(move |_| {
                cred_flag.store(true, Ordering::SeqCst);
                Err(SecurityException::default())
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
        let access = StubAccessControl {
            get_participant_security_config_fn: Some(Box::new(|_| {
                Ok(ParticipantSecurityConfig {
                    allow_unauthenticated_participants: true,
                    is_access_protected: true,
                    ..Default::default()
                })
            })),
            ..Default::default()
        };
        let auth = StubAuthentication {
            validate_local_identity_fn: Some(Box::new(|_, _, candidate_guid| {
                let mut prefix = candidate_guid.prefix();
                prefix[11] = 2;
                ValidationResult::ValidationOk(ValidateLocalIdentityOut {
                    local_identity_handle: 2,
                    adjusted_participant_guid: dust_dds::transport::types::Guid::new(
                        prefix,
                        candidate_guid.entity_id(),
                    ),
                })
            })),
            validate_remote_identity_fn: Some(Box::new(|_, _, _, _| {
                ValidationResult::ValidationPendingHandshakeMessage(ValidateRemoteIdentityOut {
                    remote_identity_handle: 202,
                    local_auth_request_token: AuthRequestMessageToken::default(),
                })
            })),
            begin_handshake_reply_fn: Some(Box::new(|_, _, _, _| {
                ValidationResult::ValidationOkFinalMessage(BeginHandshakeReplyOut {
                    handshake_handle: 20,
                    handshake_message_out: HandshakeMessageToken(DataHolder {
                        class_id: "HS:Reply".to_string(),
                        properties: vec![],
                        binary_properties: vec![],
                    }),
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
    while !cred_called.load(Ordering::SeqCst) {
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!("get_authenticated_peer_credential_token was not invoked");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    std::thread::sleep(std::time::Duration::from_millis(200));
    assert!(!validate_called.load(Ordering::SeqCst));
    assert!(!check_called.load(Ordering::SeqCst));
    assert_eq!(participant1.get_discovered_participants().unwrap().len(), 1);
}

#[test]
fn remote_participant_ignored_when_validate_remote_permissions_fails_and_access_protected() {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };

    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();
    let factory = DomainParticipantFactory::get_instance();
    let validate_called = Arc::new(AtomicBool::new(false));
    let check_called = Arc::new(AtomicBool::new(false));

    let v_flag = validate_called.clone();
    let c_flag = check_called.clone();
    let participant1 = factory
        .participant_builder(domain_id)
        .security(DdsSecurityPlugins {
            access_control_plugin: StubAccessControl {
                get_participant_security_config_fn: Some(Box::new(|_| {
                    Ok(ParticipantSecurityConfig {
                        allow_unauthenticated_participants: true,
                        is_access_protected: true,
                        ..Default::default()
                    })
                })),
                validate_remote_permissions_fn: Some(Box::new(move |_, _| {
                    v_flag.store(true, Ordering::SeqCst);
                    Err(SecurityException::default())
                })),
                check_remote_participant_fn: Some(Box::new(move |_, _, _| {
                    c_flag.store(true, Ordering::SeqCst);
                    Ok(())
                })),
                ..Default::default()
            },
            authentication_plugin: StubAuthentication::default(),
            cryptographic_plugin: (),
        })
        .create()
        .unwrap();

    let _participant2 = factory
        .participant_builder(domain_id)
        .security(DdsSecurityPlugins {
            access_control_plugin: StubAccessControl {
                get_participant_security_config_fn: Some(Box::new(|_| {
                    Ok(ParticipantSecurityConfig {
                        allow_unauthenticated_participants: true,
                        is_access_protected: true,
                        ..Default::default()
                    })
                })),
                ..Default::default()
            },
            authentication_plugin: StubAuthentication::default(),
            cryptographic_plugin: (),
        })
        .create()
        .unwrap();

    let start = Instant::now();
    while !validate_called.load(Ordering::SeqCst) {
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!("validate_remote_permissions was not invoked");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    std::thread::sleep(std::time::Duration::from_millis(200));
    assert!(!check_called.load(Ordering::SeqCst));
    assert_eq!(participant1.get_discovered_participants().unwrap().len(), 1);
}

#[test]
fn remote_participant_ignored_when_check_remote_participant_fails_and_access_protected() {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };

    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();
    let factory = DomainParticipantFactory::get_instance();
    let check_called = Arc::new(AtomicBool::new(false));
    let c_flag = check_called.clone();

    let participant1 = factory
        .participant_builder(domain_id)
        .security(DdsSecurityPlugins {
            access_control_plugin: StubAccessControl {
                get_participant_security_config_fn: Some(Box::new(|_| {
                    Ok(ParticipantSecurityConfig {
                        allow_unauthenticated_participants: true,
                        is_access_protected: true,
                        ..Default::default()
                    })
                })),
                validate_remote_permissions_fn: Some(Box::new(|_, _| Ok(42))),
                check_remote_participant_fn: Some(Box::new(move |handle, _, _| {
                    assert_eq!(*handle, 42);
                    c_flag.store(true, Ordering::SeqCst);
                    Err(SecurityException::default())
                })),
                ..Default::default()
            },
            authentication_plugin: StubAuthentication::default(),
            cryptographic_plugin: (),
        })
        .create()
        .unwrap();

    let _participant2 = factory
        .participant_builder(domain_id)
        .security(DdsSecurityPlugins {
            access_control_plugin: StubAccessControl {
                get_participant_security_config_fn: Some(Box::new(|_| {
                    Ok(ParticipantSecurityConfig {
                        allow_unauthenticated_participants: true,
                        is_access_protected: true,
                        ..Default::default()
                    })
                })),
                ..Default::default()
            },
            authentication_plugin: StubAuthentication::default(),
            cryptographic_plugin: (),
        })
        .create()
        .unwrap();

    let start = Instant::now();
    while !check_called.load(Ordering::SeqCst) {
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!("check_remote_participant was not invoked");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    std::thread::sleep(std::time::Duration::from_millis(200));
    assert_eq!(participant1.get_discovered_participants().unwrap().len(), 1);
}

#[test]
fn remote_participant_authorized_when_is_access_protected_false_and_validate_remote_permissions_succeeds()
 {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };

    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();
    let factory = DomainParticipantFactory::get_instance();
    let validate_called = Arc::new(AtomicBool::new(false));
    let check_called = Arc::new(AtomicBool::new(false));

    let v_flag = validate_called.clone();
    let c_flag = check_called.clone();
    let participant1 = factory
        .participant_builder(domain_id)
        .security(DdsSecurityPlugins {
            access_control_plugin: StubAccessControl {
                get_participant_security_config_fn: Some(Box::new(|_| {
                    Ok(ParticipantSecurityConfig {
                        allow_unauthenticated_participants: false,
                        is_access_protected: false,
                        ..Default::default()
                    })
                })),
                validate_remote_permissions_fn: Some(Box::new(move |_, _| {
                    v_flag.store(true, Ordering::SeqCst);
                    Ok(42)
                })),
                check_remote_participant_fn: Some(Box::new(move |_, _, _| {
                    c_flag.store(true, Ordering::SeqCst);
                    Ok(())
                })),
                ..Default::default()
            },
            authentication_plugin: StubAuthentication::default(),
            cryptographic_plugin: (),
        })
        .create()
        .unwrap();

    let _participant2 = factory
        .participant_builder(domain_id)
        .security(DdsSecurityPlugins {
            access_control_plugin: StubAccessControl {
                get_participant_security_config_fn: Some(Box::new(|_| {
                    Ok(ParticipantSecurityConfig {
                        allow_unauthenticated_participants: false,
                        is_access_protected: false,
                        ..Default::default()
                    })
                })),
                ..Default::default()
            },
            authentication_plugin: StubAuthentication::default(),
            cryptographic_plugin: (),
        })
        .create()
        .unwrap();

    let builtin_sub1 = participant1.get_builtin_subscriber();
    let secure_reader1 = builtin_sub1
        .lookup_datareader::<ParticipantBuiltinTopicDataSecure>(DCPS_PARTICIPANTS_SECURE)
        .unwrap()
        .unwrap();

    let start = Instant::now();
    loop {
        let samples = secure_reader1
            .read(10, ANY_SAMPLE_STATE, ANY_VIEW_STATE, ANY_INSTANCE_STATE)
            .unwrap_or_default();
        if !samples.is_empty() && validate_called.load(Ordering::SeqCst) {
            break;
        }
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!(
                "Authorization with is_access_protected=false timed out (validate_succeeds=true)"
            );
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    assert!(validate_called.load(Ordering::SeqCst));
    assert!(!check_called.load(Ordering::SeqCst));
    assert_eq!(participant1.get_discovered_participants().unwrap().len(), 2);
}

#[test]
fn remote_participant_authorized_when_is_access_protected_false_and_validate_remote_permissions_fails()
 {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };

    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();
    let factory = DomainParticipantFactory::get_instance();
    let validate_called = Arc::new(AtomicBool::new(false));
    let check_called = Arc::new(AtomicBool::new(false));

    let v_flag = validate_called.clone();
    let c_flag = check_called.clone();
    let participant1 = factory
        .participant_builder(domain_id)
        .security(DdsSecurityPlugins {
            access_control_plugin: StubAccessControl {
                get_participant_security_config_fn: Some(Box::new(|_| {
                    Ok(ParticipantSecurityConfig {
                        allow_unauthenticated_participants: false,
                        is_access_protected: false,
                        ..Default::default()
                    })
                })),
                validate_remote_permissions_fn: Some(Box::new(move |_, _| {
                    v_flag.store(true, Ordering::SeqCst);
                    Err(SecurityException::default())
                })),
                check_remote_participant_fn: Some(Box::new(move |_, _, _| {
                    c_flag.store(true, Ordering::SeqCst);
                    Ok(())
                })),
                ..Default::default()
            },
            authentication_plugin: StubAuthentication::default(),
            cryptographic_plugin: (),
        })
        .create()
        .unwrap();

    let _participant2 = factory
        .participant_builder(domain_id)
        .security(DdsSecurityPlugins {
            access_control_plugin: StubAccessControl {
                get_participant_security_config_fn: Some(Box::new(|_| {
                    Ok(ParticipantSecurityConfig {
                        allow_unauthenticated_participants: false,
                        is_access_protected: false,
                        ..Default::default()
                    })
                })),
                ..Default::default()
            },
            authentication_plugin: StubAuthentication::default(),
            cryptographic_plugin: (),
        })
        .create()
        .unwrap();

    let builtin_sub1 = participant1.get_builtin_subscriber();
    let secure_reader1 = builtin_sub1
        .lookup_datareader::<ParticipantBuiltinTopicDataSecure>(DCPS_PARTICIPANTS_SECURE)
        .unwrap()
        .unwrap();

    let start = Instant::now();
    loop {
        let samples = secure_reader1
            .read(10, ANY_SAMPLE_STATE, ANY_VIEW_STATE, ANY_INSTANCE_STATE)
            .unwrap_or_default();
        if !samples.is_empty() && validate_called.load(Ordering::SeqCst) {
            break;
        }
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!(
                "Authorization with is_access_protected=false timed out (validate_succeeds=false)"
            );
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    assert!(validate_called.load(Ordering::SeqCst));
    assert!(!check_called.load(Ordering::SeqCst));
    assert_eq!(participant1.get_discovered_participants().unwrap().len(), 2);
}

#[test]
fn remote_participant_qos_change_rechecks_access_control_and_unmatches_on_failure() {
    use dust_dds::infrastructure::{qos::DomainParticipantQos, qos_policy::UserDataQosPolicy};
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();
    let factory = DomainParticipantFactory::get_instance();
    let check_calls = Arc::new(AtomicUsize::new(0));
    let check_calls_clone = check_calls.clone();

    let participant1 = factory
        .participant_builder(domain_id)
        .security(DdsSecurityPlugins {
            access_control_plugin: StubAccessControl {
                get_participant_security_config_fn: Some(Box::new(|_| {
                    Ok(ParticipantSecurityConfig {
                        allow_unauthenticated_participants: false,
                        is_access_protected: true,
                        ..Default::default()
                    })
                })),
                validate_remote_permissions_fn: Some(Box::new(|_, _| Ok(55))),
                check_remote_participant_fn: Some(Box::new(move |handle, _, data| {
                    assert_eq!(*handle, 55);
                    check_calls_clone.fetch_add(1, Ordering::SeqCst);
                    if data.user_data().value == b"revoked" {
                        Err(SecurityException::default())
                    } else {
                        Ok(())
                    }
                })),
                ..Default::default()
            },
            authentication_plugin: StubAuthentication::default(),
            cryptographic_plugin: (),
        })
        .create()
        .unwrap();

    let participant2 = factory
        .participant_builder(domain_id)
        .security(DdsSecurityPlugins {
            access_control_plugin: StubAccessControl {
                get_participant_security_config_fn: Some(Box::new(|_| {
                    Ok(ParticipantSecurityConfig {
                        allow_unauthenticated_participants: false,
                        is_access_protected: true,
                        ..Default::default()
                    })
                })),
                ..Default::default()
            },
            authentication_plugin: StubAuthentication::default(),
            cryptographic_plugin: (),
        })
        .create()
        .unwrap();

    let topic1 = participant1
        .create_topic::<SecurityBehaviorTestMsg>(
            "QosRecheckTopic",
            "SecurityBehaviorTestMsg",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let pub1 = participant1
        .create_publisher(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let writer1 = pub1
        .create_datawriter::<SecurityBehaviorTestMsg>(
            &topic1,
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();

    let topic2 = participant2
        .create_topic::<SecurityBehaviorTestMsg>(
            "QosRecheckTopic",
            "SecurityBehaviorTestMsg",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let sub2 = participant2
        .create_subscriber(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let _reader2 = sub2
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
            && writer1.get_matched_subscriptions().unwrap().len() == 1
        {
            break;
        }
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!("Initial participant and endpoint matching timed out");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    let calls_before_update = check_calls.load(Ordering::SeqCst);
    assert!(calls_before_update >= 1);

    let mut updated_qos = DomainParticipantQos::default();
    updated_qos.user_data = UserDataQosPolicy {
        value: b"revoked".to_vec(),
    };
    participant2
        .set_qos(QosKind::Specific(updated_qos))
        .unwrap();

    let start = Instant::now();
    loop {
        if check_calls.load(Ordering::SeqCst) > calls_before_update
            && participant1.get_discovered_participants().unwrap().len() == 1
            && writer1.get_matched_subscriptions().unwrap().is_empty()
        {
            break;
        }
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!("Remote participant QoS re-check and unmatch timed out");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

#[test]
fn remote_topic_discovery_calls_check_remote_topic_and_ignores_denied_topic() {
    use std::sync::{Arc, Mutex};

    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();
    let factory = DomainParticipantFactory::get_instance();
    let checked_topics = Arc::new(Mutex::new(Vec::<(u32, i32, String)>::new()));
    let checked_clone = checked_topics.clone();

    let participant1 = factory
        .participant_builder(domain_id)
        .security(DdsSecurityPlugins {
            access_control_plugin: StubAccessControl {
                get_participant_security_config_fn: Some(Box::new(|_| {
                    Ok(ParticipantSecurityConfig {
                        allow_unauthenticated_participants: false,
                        is_access_protected: true,
                        ..Default::default()
                    })
                })),
                validate_remote_permissions_fn: Some(Box::new(|_, _| Ok(77))),
                check_remote_topic_fn: Some(Box::new(move |handle, dom_id, topic_data| {
                    let name = topic_data.name().to_string();
                    checked_clone
                        .lock()
                        .unwrap()
                        .push((*handle, dom_id, name.clone()));
                    if name == "DeniedRemoteTopic" || name == "DeniedImplicitWriterTopic" {
                        Err(SecurityException::default())
                    } else {
                        Ok(())
                    }
                })),
                ..Default::default()
            },
            authentication_plugin: StubAuthentication::default(),
            cryptographic_plugin: (),
        })
        .create()
        .unwrap();

    let participant2 = factory
        .participant_builder(domain_id)
        .security(DdsSecurityPlugins {
            access_control_plugin: StubAccessControl {
                get_participant_security_config_fn: Some(Box::new(|_| {
                    Ok(ParticipantSecurityConfig {
                        allow_unauthenticated_participants: false,
                        is_access_protected: true,
                        ..Default::default()
                    })
                })),
                ..Default::default()
            },
            authentication_plugin: StubAuthentication::default(),
            cryptographic_plugin: (),
        })
        .create()
        .unwrap();

    // Local topic on participant1 should NOT trigger check_remote_topic on participant1.
    let _local_topic = participant1
        .create_topic::<SecurityBehaviorTestMsg>(
            "LocalOnlyTopic",
            "SecurityBehaviorTestMsg",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();

    // Wait for participant discovery & authentication to complete first.
    let start = Instant::now();
    loop {
        if participant1.get_discovered_participants().unwrap().len() == 2 {
            break;
        }
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!("Participant discovery timed out");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    // Create allowed and denied topics on participant2, plus a writer on a denied topic to
    // also exercise implicit topic discovery via SEDP Publications.
    let _allowed_topic = participant2
        .create_topic::<SecurityBehaviorTestMsg>(
            "AllowedRemoteTopic",
            "SecurityBehaviorTestMsg",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let _denied_topic = participant2
        .create_topic::<SecurityBehaviorTestMsg>(
            "DeniedRemoteTopic",
            "SecurityBehaviorTestMsg",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let denied_implicit_topic = participant2
        .create_topic::<SecurityBehaviorTestMsg>(
            "DeniedImplicitWriterTopic",
            "SecurityBehaviorTestMsg",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let pub2 = participant2
        .create_publisher(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let _denied_writer = pub2
        .create_datawriter::<SecurityBehaviorTestMsg>(
            &denied_implicit_topic,
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();

    let start = Instant::now();
    loop {
        let checked = checked_topics.lock().unwrap();
        let saw_allowed = checked
            .iter()
            .any(|(h, d, n)| *h == 77 && *d == domain_id && n == "AllowedRemoteTopic");
        let saw_denied = checked
            .iter()
            .any(|(h, d, n)| *h == 77 && *d == domain_id && n == "DeniedRemoteTopic");
        let saw_denied_implicit = checked
            .iter()
            .any(|(h, d, n)| *h == 77 && *d == domain_id && n == "DeniedImplicitWriterTopic");
        drop(checked);

        if saw_allowed && saw_denied && saw_denied_implicit {
            break;
        }
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!(
                "check_remote_topic was not called for all remote topics: {:?}",
                *checked_topics.lock().unwrap()
            );
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    let checked = checked_topics.lock().unwrap();
    assert!(!checked.iter().any(|(_, _, n)| n == "LocalOnlyTopic"));
    drop(checked);

    let discovered_topic_names: Vec<String> = participant1
        .get_discovered_topics()
        .unwrap()
        .into_iter()
        .filter_map(|handle| {
            participant1
                .get_discovered_topic_data(handle)
                .ok()
                .map(|d| d.name().to_string())
        })
        .collect();

    assert!(
        discovered_topic_names
            .iter()
            .any(|n| n == "AllowedRemoteTopic")
    );
    assert!(
        !discovered_topic_names
            .iter()
            .any(|n| n == "DeniedRemoteTopic")
    );
    assert!(
        !discovered_topic_names
            .iter()
            .any(|n| n == "DeniedImplicitWriterTopic")
    );
}

#[derive(Debug, PartialEq, dust_dds::infrastructure::type_support::DdsType)]
struct KeyedSecurityBehaviorTestMsg {
    #[dust_dds(key)]
    id: i32,
    value: i32,
}

#[test]
fn unauthenticated_remote_endpoints_respect_read_and_write_protection() {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };

    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();
    let factory = DomainParticipantFactory::get_instance();
    let ac_remote_called = Arc::new(AtomicBool::new(false));

    let ac_flag1 = ac_remote_called.clone();
    let ac_flag2 = ac_remote_called.clone();
    let ac_flag3 = ac_remote_called.clone();
    let ac_flag4 = ac_remote_called.clone();

    let protected_cfg = EndpointSecurityConfig {
        parent: TopicSecurityConfig {
            is_read_protected: true,
            is_write_protected: true,
            is_discovery_protected: false,
            is_liveliness_protected: false,
        },
        ..Default::default()
    };
    let unprotected_cfg = EndpointSecurityConfig {
        parent: TopicSecurityConfig {
            is_read_protected: false,
            is_write_protected: false,
            is_discovery_protected: false,
            is_liveliness_protected: false,
        },
        ..Default::default()
    };

    let prot_w = protected_cfg.clone();
    let unprot_w = unprotected_cfg.clone();
    let prot_r = protected_cfg;
    let unprot_r = unprotected_cfg;

    let participant1 = factory
        .participant_builder(domain_id)
        .security(DdsSecurityPlugins {
            access_control_plugin: StubAccessControl {
                get_participant_security_config_fn: Some(Box::new(|_| {
                    Ok(ParticipantSecurityConfig {
                        allow_unauthenticated_participants: true,
                        is_access_protected: false,
                        ..Default::default()
                    })
                })),
                get_datawriter_security_config_fn: Some(Box::new(move |_, topic_name, _, _| {
                    if topic_name == "ProtectedUnauthTopic" {
                        Ok(prot_w.clone())
                    } else {
                        Ok(unprot_w.clone())
                    }
                })),
                get_datareader_security_config_fn: Some(Box::new(move |_, topic_name, _, _| {
                    if topic_name == "ProtectedUnauthTopic" {
                        Ok(prot_r.clone())
                    } else {
                        Ok(unprot_r.clone())
                    }
                })),
                check_remote_datawriter_fn: Some(Box::new(move |_, _, _| {
                    ac_flag1.store(true, Ordering::SeqCst);
                    Ok(())
                })),
                check_remote_datareader_fn: Some(Box::new(move |_, _, _| {
                    ac_flag2.store(true, Ordering::SeqCst);
                    Ok(Default::default())
                })),
                check_local_datawriter_match_fn: Some(Box::new(move |_, _, _, _| {
                    ac_flag3.store(true, Ordering::SeqCst);
                    Ok(())
                })),
                check_local_datareader_match_fn: Some(Box::new(move |_, _, _, _| {
                    ac_flag4.store(true, Ordering::SeqCst);
                    Ok(())
                })),
                ..Default::default()
            },
            authentication_plugin: StubAuthentication::default(),
            cryptographic_plugin: (),
        })
        .create()
        .unwrap();

    // Unauthenticated remote participant (no security plugins).
    let participant2 = factory
        .create_participant(domain_id, QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();

    let prot_t1 = participant1
        .create_topic::<SecurityBehaviorTestMsg>(
            "ProtectedUnauthTopic",
            "SecurityBehaviorTestMsg",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let unprot_t1 = participant1
        .create_topic::<SecurityBehaviorTestMsg>(
            "UnprotectedUnauthTopic",
            "SecurityBehaviorTestMsg",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let pub1 = participant1
        .create_publisher(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let sub1 = participant1
        .create_subscriber(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let prot_w1 = pub1
        .create_datawriter::<SecurityBehaviorTestMsg>(
            &prot_t1,
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let prot_r1 = sub1
        .create_datareader::<SecurityBehaviorTestMsg>(
            &prot_t1,
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let unprot_w1 = pub1
        .create_datawriter::<SecurityBehaviorTestMsg>(
            &unprot_t1,
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let unprot_r1 = sub1
        .create_datareader::<SecurityBehaviorTestMsg>(
            &unprot_t1,
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();

    let prot_t2 = participant2
        .create_topic::<SecurityBehaviorTestMsg>(
            "ProtectedUnauthTopic",
            "SecurityBehaviorTestMsg",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let unprot_t2 = participant2
        .create_topic::<SecurityBehaviorTestMsg>(
            "UnprotectedUnauthTopic",
            "SecurityBehaviorTestMsg",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let pub2 = participant2
        .create_publisher(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let sub2 = participant2
        .create_subscriber(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let _prot_w2 = pub2
        .create_datawriter::<SecurityBehaviorTestMsg>(
            &prot_t2,
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let _prot_r2 = sub2
        .create_datareader::<SecurityBehaviorTestMsg>(
            &prot_t2,
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let _unprot_w2 = pub2
        .create_datawriter::<SecurityBehaviorTestMsg>(
            &unprot_t2,
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let _unprot_r2 = sub2
        .create_datareader::<SecurityBehaviorTestMsg>(
            &unprot_t2,
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();

    let start = Instant::now();
    loop {
        if unprot_w1.get_matched_subscriptions().unwrap().len() == 2
            && unprot_r1.get_matched_publications().unwrap().len() == 2
        {
            break;
        }
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!("Unprotected topic matching with unauthenticated participant timed out");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    std::thread::sleep(std::time::Duration::from_millis(200));
    // Protected endpoints on participant1 only match local counterpart (len == 1), NOT participant2.
    assert_eq!(prot_w1.get_matched_subscriptions().unwrap().len(), 1);
    assert_eq!(prot_r1.get_matched_publications().unwrap().len(), 1);
    assert!(!ac_remote_called.load(Ordering::SeqCst));
}

#[test]
fn authenticated_remote_endpoints_unprotected_topic_skips_access_control() {
    use dust_dds::infrastructure::{
        qos::{DataReaderQos, DataWriterQos},
        qos_policy::ReliabilityQosPolicy,
        sample_info::InstanceStateKind,
        time::{Duration, DurationKind},
    };
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };

    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();
    let factory = DomainParticipantFactory::get_instance();
    let any_endpoint_ac_called = Arc::new(AtomicBool::new(false));

    let f1 = any_endpoint_ac_called.clone();
    let f2 = any_endpoint_ac_called.clone();
    let f3 = any_endpoint_ac_called.clone();
    let f4 = any_endpoint_ac_called.clone();
    let f5 = any_endpoint_ac_called.clone();
    let f6 = any_endpoint_ac_called.clone();

    let unprotected_cfg = EndpointSecurityConfig {
        parent: TopicSecurityConfig {
            is_read_protected: false,
            is_write_protected: false,
            is_discovery_protected: false,
            is_liveliness_protected: false,
        },
        ..Default::default()
    };

    let u1 = unprotected_cfg.clone();
    let u2 = unprotected_cfg.clone();
    let participant1 = factory
        .participant_builder(domain_id)
        .security(DdsSecurityPlugins {
            access_control_plugin: StubAccessControl {
                get_participant_security_config_fn: Some(Box::new(|_| {
                    Ok(ParticipantSecurityConfig {
                        allow_unauthenticated_participants: false,
                        is_access_protected: true,
                        ..Default::default()
                    })
                })),
                get_datawriter_security_config_fn: Some(Box::new(move |_, _, _, _| Ok(u1.clone()))),
                get_datareader_security_config_fn: Some(Box::new(move |_, _, _, _| Ok(u2.clone()))),
                check_remote_datawriter_fn: Some(Box::new(move |_, _, _| {
                    f1.store(true, Ordering::SeqCst);
                    Ok(())
                })),
                check_remote_datareader_fn: Some(Box::new(move |_, _, _| {
                    f2.store(true, Ordering::SeqCst);
                    Ok(Default::default())
                })),
                check_local_datawriter_match_fn: Some(Box::new(move |_, _, _, _| {
                    f3.store(true, Ordering::SeqCst);
                    Ok(())
                })),
                check_local_datareader_match_fn: Some(Box::new(move |_, _, _, _| {
                    f4.store(true, Ordering::SeqCst);
                    Ok(())
                })),
                check_remote_datawriter_register_instance_fn: Some(Box::new(move |_, _, _, _| {
                    f5.store(true, Ordering::SeqCst);
                    Ok(())
                })),
                check_remote_datawriter_dispose_instance_fn: Some(Box::new(move |_, _, _, _| {
                    f6.store(true, Ordering::SeqCst);
                    Ok(())
                })),
                ..Default::default()
            },
            authentication_plugin: StubAuthentication::default(),
            cryptographic_plugin: (),
        })
        .create()
        .unwrap();

    let participant2 = factory
        .participant_builder(domain_id)
        .security(DdsSecurityPlugins {
            access_control_plugin: StubAccessControl {
                get_participant_security_config_fn: Some(Box::new(|_| {
                    Ok(ParticipantSecurityConfig {
                        allow_unauthenticated_participants: false,
                        is_access_protected: true,
                        ..Default::default()
                    })
                })),
                ..Default::default()
            },
            authentication_plugin: StubAuthentication::default(),
            cryptographic_plugin: (),
        })
        .create()
        .unwrap();

    let topic1 = participant1
        .create_topic::<KeyedSecurityBehaviorTestMsg>(
            "AuthUnprotectedTopic",
            "KeyedSecurityBehaviorTestMsg",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let sub1 = participant1
        .create_subscriber(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let mut reader_qos = DataReaderQos::default();
    reader_qos.reliability = ReliabilityQosPolicy {
        kind: ReliabilityQosPolicyKind::Reliable,
        max_blocking_time: DurationKind::Finite(Duration::new(1, 0)),
    };
    let reader1 = sub1
        .create_datareader::<KeyedSecurityBehaviorTestMsg>(
            &topic1,
            QosKind::Specific(reader_qos),
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();

    let topic2 = participant2
        .create_topic::<KeyedSecurityBehaviorTestMsg>(
            "AuthUnprotectedTopic",
            "KeyedSecurityBehaviorTestMsg",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let pub2 = participant2
        .create_publisher(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let mut writer_qos = DataWriterQos::default();
    writer_qos.reliability = ReliabilityQosPolicy {
        kind: ReliabilityQosPolicyKind::Reliable,
        max_blocking_time: DurationKind::Finite(Duration::new(1, 0)),
    };
    let writer2 = pub2
        .create_datawriter::<KeyedSecurityBehaviorTestMsg>(
            &topic2,
            QosKind::Specific(writer_qos),
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();

    let start = Instant::now();
    loop {
        if reader1.get_matched_publications().unwrap().len() == 1
            && writer2.get_matched_subscriptions().unwrap().len() == 1
        {
            break;
        }
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!("Unprotected authenticated endpoint matching timed out");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    writer2
        .write(KeyedSecurityBehaviorTestMsg { id: 1, value: 10 }, None)
        .unwrap();
    writer2
        .write(KeyedSecurityBehaviorTestMsg { id: 1, value: 20 }, None)
        .unwrap();
    writer2
        .dispose(KeyedSecurityBehaviorTestMsg { id: 1, value: 20 }, None)
        .unwrap();

    let start = Instant::now();
    loop {
        let samples = reader1
            .read(10, ANY_SAMPLE_STATE, ANY_VIEW_STATE, ANY_INSTANCE_STATE)
            .unwrap_or_default();
        if samples
            .iter()
            .any(|s| s.sample_info.instance_state == InstanceStateKind::NotAliveDisposed)
        {
            break;
        }
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!("Unprotected sample/dispose delivery timed out");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    assert!(!any_endpoint_ac_called.load(Ordering::SeqCst));
}

#[test]
fn authenticated_remote_datawriter_matches_when_write_protected_checks_succeed() {
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    };

    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();
    let factory = DomainParticipantFactory::get_instance();
    let remote_check_args = Arc::new(Mutex::new(None::<(u32, i32, String)>));
    let match_check_called = Arc::new(AtomicBool::new(false));
    let match_check_handles = Arc::new(Mutex::new(None::<(u32, u32)>));

    let r_args = remote_check_args.clone();
    let m_called = match_check_called.clone();
    let m_handles = match_check_handles.clone();

    let participant1 = factory
        .participant_builder(domain_id)
        .security(DdsSecurityPlugins {
            access_control_plugin: StubAccessControl {
                validate_local_permissions_fn: Some(Box::new(|_, _| Ok(11))),
                validate_remote_permissions_fn: Some(Box::new(|_, _| Ok(22))),
                get_participant_security_config_fn: Some(Box::new(|_| {
                    Ok(ParticipantSecurityConfig {
                        allow_unauthenticated_participants: false,
                        is_access_protected: true,
                        ..Default::default()
                    })
                })),
                get_datareader_security_config_fn: Some(Box::new(|_, _, _, _| {
                    Ok(EndpointSecurityConfig {
                        parent: TopicSecurityConfig {
                            is_read_protected: false,
                            is_write_protected: true,
                            is_discovery_protected: false,
                            is_liveliness_protected: false,
                        },
                        ..Default::default()
                    })
                })),
                check_remote_datawriter_fn: Some(Box::new(move |perm, dom, pub_data| {
                    *r_args.lock().unwrap() = Some((*perm, dom, pub_data.topic_name().to_string()));
                    Ok(())
                })),
                check_local_datareader_match_fn: Some(Box::new(
                    move |local_perm, remote_perm, _, _| {
                        m_called.store(true, Ordering::SeqCst);
                        *m_handles.lock().unwrap() = Some((*local_perm, *remote_perm));
                        Ok(())
                    },
                )),
                ..Default::default()
            },
            authentication_plugin: StubAuthentication::default(),
            cryptographic_plugin: (),
        })
        .create()
        .unwrap();

    let participant2 = factory
        .participant_builder(domain_id)
        .security(DdsSecurityPlugins {
            access_control_plugin: StubAccessControl {
                get_participant_security_config_fn: Some(Box::new(|_| {
                    Ok(ParticipantSecurityConfig {
                        allow_unauthenticated_participants: false,
                        is_access_protected: true,
                        ..Default::default()
                    })
                })),
                ..Default::default()
            },
            authentication_plugin: StubAuthentication::default(),
            cryptographic_plugin: (),
        })
        .create()
        .unwrap();

    let topic1 = participant1
        .create_topic::<SecurityBehaviorTestMsg>(
            "WriteProtectedTopic",
            "SecurityBehaviorTestMsg",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let sub1 = participant1
        .create_subscriber(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let reader1 = sub1
        .create_datareader::<SecurityBehaviorTestMsg>(
            &topic1,
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();

    let topic2 = participant2
        .create_topic::<SecurityBehaviorTestMsg>(
            "WriteProtectedTopic",
            "SecurityBehaviorTestMsg",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let pub2 = participant2
        .create_publisher(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let _writer2 = pub2
        .create_datawriter::<SecurityBehaviorTestMsg>(
            &topic2,
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();

    let start = Instant::now();
    while remote_check_args.lock().unwrap().is_none() {
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!("check_remote_datawriter was not invoked");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    assert_eq!(
        *remote_check_args.lock().unwrap(),
        Some((22, domain_id, "WriteProtectedTopic".to_string()))
    );

    let start = Instant::now();
    while reader1.get_matched_publications().unwrap().len() != 1 {
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!("Expected reader1 to match remote writer2");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(match_check_called.load(Ordering::SeqCst));
    assert_eq!(*match_check_handles.lock().unwrap(), Some((11, 22)));
}

#[test]
fn authenticated_remote_datawriter_not_matched_when_check_remote_datawriter_fails() {
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    };

    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();
    let factory = DomainParticipantFactory::get_instance();
    let remote_check_args = Arc::new(Mutex::new(None::<(u32, i32, String)>));
    let match_check_called = Arc::new(AtomicBool::new(false));

    let r_args = remote_check_args.clone();
    let m_called = match_check_called.clone();

    let participant1 = factory
        .participant_builder(domain_id)
        .security(DdsSecurityPlugins {
            access_control_plugin: StubAccessControl {
                validate_local_permissions_fn: Some(Box::new(|_, _| Ok(11))),
                validate_remote_permissions_fn: Some(Box::new(|_, _| Ok(22))),
                get_participant_security_config_fn: Some(Box::new(|_| {
                    Ok(ParticipantSecurityConfig {
                        allow_unauthenticated_participants: false,
                        is_access_protected: true,
                        ..Default::default()
                    })
                })),
                get_datareader_security_config_fn: Some(Box::new(|_, _, _, _| {
                    Ok(EndpointSecurityConfig {
                        parent: TopicSecurityConfig {
                            is_read_protected: false,
                            is_write_protected: true,
                            is_discovery_protected: false,
                            is_liveliness_protected: false,
                        },
                        ..Default::default()
                    })
                })),
                check_remote_datawriter_fn: Some(Box::new(move |perm, dom, pub_data| {
                    *r_args.lock().unwrap() = Some((*perm, dom, pub_data.topic_name().to_string()));
                    Err(SecurityException::default())
                })),
                check_local_datareader_match_fn: Some(Box::new(move |_, _, _, _| {
                    m_called.store(true, Ordering::SeqCst);
                    Ok(())
                })),
                ..Default::default()
            },
            authentication_plugin: StubAuthentication::default(),
            cryptographic_plugin: (),
        })
        .create()
        .unwrap();

    let participant2 = factory
        .participant_builder(domain_id)
        .security(DdsSecurityPlugins {
            access_control_plugin: StubAccessControl {
                get_participant_security_config_fn: Some(Box::new(|_| {
                    Ok(ParticipantSecurityConfig {
                        allow_unauthenticated_participants: false,
                        is_access_protected: true,
                        ..Default::default()
                    })
                })),
                ..Default::default()
            },
            authentication_plugin: StubAuthentication::default(),
            cryptographic_plugin: (),
        })
        .create()
        .unwrap();

    let topic1 = participant1
        .create_topic::<SecurityBehaviorTestMsg>(
            "WriteProtectedTopic",
            "SecurityBehaviorTestMsg",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let sub1 = participant1
        .create_subscriber(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let reader1 = sub1
        .create_datareader::<SecurityBehaviorTestMsg>(
            &topic1,
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();

    let topic2 = participant2
        .create_topic::<SecurityBehaviorTestMsg>(
            "WriteProtectedTopic",
            "SecurityBehaviorTestMsg",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let pub2 = participant2
        .create_publisher(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let _writer2 = pub2
        .create_datawriter::<SecurityBehaviorTestMsg>(
            &topic2,
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();

    let start = Instant::now();
    while remote_check_args.lock().unwrap().is_none() {
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!("check_remote_datawriter was not invoked");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    assert_eq!(
        *remote_check_args.lock().unwrap(),
        Some((22, domain_id, "WriteProtectedTopic".to_string()))
    );

    std::thread::sleep(std::time::Duration::from_millis(200));
    assert!(!match_check_called.load(Ordering::SeqCst));
    assert!(reader1.get_matched_publications().unwrap().is_empty());
}

#[test]
fn authenticated_remote_datawriter_not_matched_when_check_local_datareader_match_fails() {
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    };

    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();
    let factory = DomainParticipantFactory::get_instance();
    let remote_check_args = Arc::new(Mutex::new(None::<(u32, i32, String)>));
    let match_check_called = Arc::new(AtomicBool::new(false));
    let match_check_handles = Arc::new(Mutex::new(None::<(u32, u32)>));

    let r_args = remote_check_args.clone();
    let m_called = match_check_called.clone();
    let m_handles = match_check_handles.clone();

    let participant1 = factory
        .participant_builder(domain_id)
        .security(DdsSecurityPlugins {
            access_control_plugin: StubAccessControl {
                validate_local_permissions_fn: Some(Box::new(|_, _| Ok(11))),
                validate_remote_permissions_fn: Some(Box::new(|_, _| Ok(22))),
                get_participant_security_config_fn: Some(Box::new(|_| {
                    Ok(ParticipantSecurityConfig {
                        allow_unauthenticated_participants: false,
                        is_access_protected: true,
                        ..Default::default()
                    })
                })),
                get_datareader_security_config_fn: Some(Box::new(|_, _, _, _| {
                    Ok(EndpointSecurityConfig {
                        parent: TopicSecurityConfig {
                            is_read_protected: false,
                            is_write_protected: true,
                            is_discovery_protected: false,
                            is_liveliness_protected: false,
                        },
                        ..Default::default()
                    })
                })),
                check_remote_datawriter_fn: Some(Box::new(move |perm, dom, pub_data| {
                    *r_args.lock().unwrap() = Some((*perm, dom, pub_data.topic_name().to_string()));
                    Ok(())
                })),
                check_local_datareader_match_fn: Some(Box::new(
                    move |local_perm, remote_perm, _, _| {
                        m_called.store(true, Ordering::SeqCst);
                        *m_handles.lock().unwrap() = Some((*local_perm, *remote_perm));
                        Err(SecurityException::default())
                    },
                )),
                ..Default::default()
            },
            authentication_plugin: StubAuthentication::default(),
            cryptographic_plugin: (),
        })
        .create()
        .unwrap();

    let participant2 = factory
        .participant_builder(domain_id)
        .security(DdsSecurityPlugins {
            access_control_plugin: StubAccessControl {
                get_participant_security_config_fn: Some(Box::new(|_| {
                    Ok(ParticipantSecurityConfig {
                        allow_unauthenticated_participants: false,
                        is_access_protected: true,
                        ..Default::default()
                    })
                })),
                ..Default::default()
            },
            authentication_plugin: StubAuthentication::default(),
            cryptographic_plugin: (),
        })
        .create()
        .unwrap();

    let topic1 = participant1
        .create_topic::<SecurityBehaviorTestMsg>(
            "WriteProtectedTopic",
            "SecurityBehaviorTestMsg",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let sub1 = participant1
        .create_subscriber(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let reader1 = sub1
        .create_datareader::<SecurityBehaviorTestMsg>(
            &topic1,
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();

    let topic2 = participant2
        .create_topic::<SecurityBehaviorTestMsg>(
            "WriteProtectedTopic",
            "SecurityBehaviorTestMsg",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let pub2 = participant2
        .create_publisher(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let _writer2 = pub2
        .create_datawriter::<SecurityBehaviorTestMsg>(
            &topic2,
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();

    let start = Instant::now();
    while remote_check_args.lock().unwrap().is_none() {
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!("check_remote_datawriter was not invoked");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    assert_eq!(
        *remote_check_args.lock().unwrap(),
        Some((22, domain_id, "WriteProtectedTopic".to_string()))
    );

    std::thread::sleep(std::time::Duration::from_millis(200));
    assert!(match_check_called.load(Ordering::SeqCst));
    assert!(reader1.get_matched_publications().unwrap().is_empty());
}

#[test]
fn authenticated_remote_datareader_matches_when_read_protected_checks_succeed() {
    use dust_dds::security::plugins::access_control::CheckRemoteDataReaderOut;
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    };

    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();
    let factory = DomainParticipantFactory::get_instance();
    let remote_check_args = Arc::new(Mutex::new(None::<(u32, i32, String)>));
    let match_check_called = Arc::new(AtomicBool::new(false));
    let match_check_handles = Arc::new(Mutex::new(None::<(u32, u32)>));

    let r_args = remote_check_args.clone();
    let m_called = match_check_called.clone();
    let m_handles = match_check_handles.clone();

    let participant1 = factory
        .participant_builder(domain_id)
        .security(DdsSecurityPlugins {
            access_control_plugin: StubAccessControl {
                validate_local_permissions_fn: Some(Box::new(|_, _| Ok(33))),
                validate_remote_permissions_fn: Some(Box::new(|_, _| Ok(44))),
                get_participant_security_config_fn: Some(Box::new(|_| {
                    Ok(ParticipantSecurityConfig {
                        allow_unauthenticated_participants: false,
                        is_access_protected: true,
                        ..Default::default()
                    })
                })),
                get_datawriter_security_config_fn: Some(Box::new(|_, _, _, _| {
                    Ok(EndpointSecurityConfig {
                        parent: TopicSecurityConfig {
                            is_read_protected: true,
                            is_write_protected: false,
                            is_discovery_protected: false,
                            is_liveliness_protected: false,
                        },
                        ..Default::default()
                    })
                })),
                check_remote_datareader_fn: Some(Box::new(move |perm, dom, sub_data| {
                    *r_args.lock().unwrap() = Some((*perm, dom, sub_data.topic_name().to_string()));
                    Ok(CheckRemoteDataReaderOut { relay_only: true })
                })),
                check_local_datawriter_match_fn: Some(Box::new(
                    move |local_perm, remote_perm, _, _| {
                        m_called.store(true, Ordering::SeqCst);
                        *m_handles.lock().unwrap() = Some((*local_perm, *remote_perm));
                        Ok(())
                    },
                )),
                ..Default::default()
            },
            authentication_plugin: StubAuthentication::default(),
            cryptographic_plugin: (),
        })
        .create()
        .unwrap();

    let participant2 = factory
        .participant_builder(domain_id)
        .security(DdsSecurityPlugins {
            access_control_plugin: StubAccessControl {
                get_participant_security_config_fn: Some(Box::new(|_| {
                    Ok(ParticipantSecurityConfig {
                        allow_unauthenticated_participants: false,
                        is_access_protected: true,
                        ..Default::default()
                    })
                })),
                ..Default::default()
            },
            authentication_plugin: StubAuthentication::default(),
            cryptographic_plugin: (),
        })
        .create()
        .unwrap();

    let topic1 = participant1
        .create_topic::<SecurityBehaviorTestMsg>(
            "ReadProtectedTopic",
            "SecurityBehaviorTestMsg",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let pub1 = participant1
        .create_publisher(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let writer1 = pub1
        .create_datawriter::<SecurityBehaviorTestMsg>(
            &topic1,
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();

    let topic2 = participant2
        .create_topic::<SecurityBehaviorTestMsg>(
            "ReadProtectedTopic",
            "SecurityBehaviorTestMsg",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let sub2 = participant2
        .create_subscriber(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let _reader2 = sub2
        .create_datareader::<SecurityBehaviorTestMsg>(
            &topic2,
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();

    let start = Instant::now();
    while remote_check_args.lock().unwrap().is_none() {
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!("check_remote_datareader was not invoked");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    assert_eq!(
        *remote_check_args.lock().unwrap(),
        Some((44, domain_id, "ReadProtectedTopic".to_string()))
    );

    let start = Instant::now();
    while writer1.get_matched_subscriptions().unwrap().len() != 1 {
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!("Expected writer1 to match remote reader2");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(match_check_called.load(Ordering::SeqCst));
    assert_eq!(*match_check_handles.lock().unwrap(), Some((33, 44)));
}

#[test]
fn authenticated_remote_datareader_not_matched_when_check_remote_datareader_fails() {
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    };

    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();
    let factory = DomainParticipantFactory::get_instance();
    let remote_check_args = Arc::new(Mutex::new(None::<(u32, i32, String)>));
    let match_check_called = Arc::new(AtomicBool::new(false));

    let r_args = remote_check_args.clone();
    let m_called = match_check_called.clone();

    let participant1 = factory
        .participant_builder(domain_id)
        .security(DdsSecurityPlugins {
            access_control_plugin: StubAccessControl {
                validate_local_permissions_fn: Some(Box::new(|_, _| Ok(33))),
                validate_remote_permissions_fn: Some(Box::new(|_, _| Ok(44))),
                get_participant_security_config_fn: Some(Box::new(|_| {
                    Ok(ParticipantSecurityConfig {
                        allow_unauthenticated_participants: false,
                        is_access_protected: true,
                        ..Default::default()
                    })
                })),
                get_datawriter_security_config_fn: Some(Box::new(|_, _, _, _| {
                    Ok(EndpointSecurityConfig {
                        parent: TopicSecurityConfig {
                            is_read_protected: true,
                            is_write_protected: false,
                            is_discovery_protected: false,
                            is_liveliness_protected: false,
                        },
                        ..Default::default()
                    })
                })),
                check_remote_datareader_fn: Some(Box::new(move |perm, dom, sub_data| {
                    *r_args.lock().unwrap() = Some((*perm, dom, sub_data.topic_name().to_string()));
                    Err(SecurityException::default())
                })),
                check_local_datawriter_match_fn: Some(Box::new(move |_, _, _, _| {
                    m_called.store(true, Ordering::SeqCst);
                    Ok(())
                })),
                ..Default::default()
            },
            authentication_plugin: StubAuthentication::default(),
            cryptographic_plugin: (),
        })
        .create()
        .unwrap();

    let participant2 = factory
        .participant_builder(domain_id)
        .security(DdsSecurityPlugins {
            access_control_plugin: StubAccessControl {
                get_participant_security_config_fn: Some(Box::new(|_| {
                    Ok(ParticipantSecurityConfig {
                        allow_unauthenticated_participants: false,
                        is_access_protected: true,
                        ..Default::default()
                    })
                })),
                ..Default::default()
            },
            authentication_plugin: StubAuthentication::default(),
            cryptographic_plugin: (),
        })
        .create()
        .unwrap();

    let topic1 = participant1
        .create_topic::<SecurityBehaviorTestMsg>(
            "ReadProtectedTopic",
            "SecurityBehaviorTestMsg",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let pub1 = participant1
        .create_publisher(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let writer1 = pub1
        .create_datawriter::<SecurityBehaviorTestMsg>(
            &topic1,
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();

    let topic2 = participant2
        .create_topic::<SecurityBehaviorTestMsg>(
            "ReadProtectedTopic",
            "SecurityBehaviorTestMsg",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let sub2 = participant2
        .create_subscriber(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let _reader2 = sub2
        .create_datareader::<SecurityBehaviorTestMsg>(
            &topic2,
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();

    let start = Instant::now();
    while remote_check_args.lock().unwrap().is_none() {
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!("check_remote_datareader was not invoked");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    assert_eq!(
        *remote_check_args.lock().unwrap(),
        Some((44, domain_id, "ReadProtectedTopic".to_string()))
    );

    std::thread::sleep(std::time::Duration::from_millis(200));
    assert!(!match_check_called.load(Ordering::SeqCst));
    assert!(writer1.get_matched_subscriptions().unwrap().is_empty());
}

#[test]
fn authenticated_remote_datareader_not_matched_when_check_local_datawriter_match_fails() {
    use dust_dds::security::plugins::access_control::CheckRemoteDataReaderOut;
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    };

    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();
    let factory = DomainParticipantFactory::get_instance();
    let remote_check_args = Arc::new(Mutex::new(None::<(u32, i32, String)>));
    let match_check_called = Arc::new(AtomicBool::new(false));
    let match_check_handles = Arc::new(Mutex::new(None::<(u32, u32)>));

    let r_args = remote_check_args.clone();
    let m_called = match_check_called.clone();
    let m_handles = match_check_handles.clone();

    let participant1 = factory
        .participant_builder(domain_id)
        .security(DdsSecurityPlugins {
            access_control_plugin: StubAccessControl {
                validate_local_permissions_fn: Some(Box::new(|_, _| Ok(33))),
                validate_remote_permissions_fn: Some(Box::new(|_, _| Ok(44))),
                get_participant_security_config_fn: Some(Box::new(|_| {
                    Ok(ParticipantSecurityConfig {
                        allow_unauthenticated_participants: false,
                        is_access_protected: true,
                        ..Default::default()
                    })
                })),
                get_datawriter_security_config_fn: Some(Box::new(|_, _, _, _| {
                    Ok(EndpointSecurityConfig {
                        parent: TopicSecurityConfig {
                            is_read_protected: true,
                            is_write_protected: false,
                            is_discovery_protected: false,
                            is_liveliness_protected: false,
                        },
                        ..Default::default()
                    })
                })),
                check_remote_datareader_fn: Some(Box::new(move |perm, dom, sub_data| {
                    *r_args.lock().unwrap() = Some((*perm, dom, sub_data.topic_name().to_string()));
                    Ok(CheckRemoteDataReaderOut { relay_only: true })
                })),
                check_local_datawriter_match_fn: Some(Box::new(
                    move |local_perm, remote_perm, _, _| {
                        m_called.store(true, Ordering::SeqCst);
                        *m_handles.lock().unwrap() = Some((*local_perm, *remote_perm));
                        Err(SecurityException::default())
                    },
                )),
                ..Default::default()
            },
            authentication_plugin: StubAuthentication::default(),
            cryptographic_plugin: (),
        })
        .create()
        .unwrap();

    let participant2 = factory
        .participant_builder(domain_id)
        .security(DdsSecurityPlugins {
            access_control_plugin: StubAccessControl {
                get_participant_security_config_fn: Some(Box::new(|_| {
                    Ok(ParticipantSecurityConfig {
                        allow_unauthenticated_participants: false,
                        is_access_protected: true,
                        ..Default::default()
                    })
                })),
                ..Default::default()
            },
            authentication_plugin: StubAuthentication::default(),
            cryptographic_plugin: (),
        })
        .create()
        .unwrap();

    let topic1 = participant1
        .create_topic::<SecurityBehaviorTestMsg>(
            "ReadProtectedTopic",
            "SecurityBehaviorTestMsg",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let pub1 = participant1
        .create_publisher(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let writer1 = pub1
        .create_datawriter::<SecurityBehaviorTestMsg>(
            &topic1,
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();

    let topic2 = participant2
        .create_topic::<SecurityBehaviorTestMsg>(
            "ReadProtectedTopic",
            "SecurityBehaviorTestMsg",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let sub2 = participant2
        .create_subscriber(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let _reader2 = sub2
        .create_datareader::<SecurityBehaviorTestMsg>(
            &topic2,
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();

    let start = Instant::now();
    while remote_check_args.lock().unwrap().is_none() {
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!("check_remote_datareader was not invoked");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    assert_eq!(
        *remote_check_args.lock().unwrap(),
        Some((44, domain_id, "ReadProtectedTopic".to_string()))
    );

    std::thread::sleep(std::time::Duration::from_millis(200));
    assert!(match_check_called.load(Ordering::SeqCst));
    assert!(writer1.get_matched_subscriptions().unwrap().is_empty());
}

#[test]
fn remote_endpoint_qos_change_rechecks_access_control_and_unmatches_on_failure() {
    use dust_dds::infrastructure::{
        qos::{DataReaderQos, DataWriterQos},
        qos_policy::UserDataQosPolicy,
    };
    use dust_dds::security::plugins::access_control::CheckRemoteDataReaderOut;

    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();
    let factory = DomainParticipantFactory::get_instance();

    let participant1 = factory
        .participant_builder(domain_id)
        .security(DdsSecurityPlugins {
            access_control_plugin: StubAccessControl {
                get_participant_security_config_fn: Some(Box::new(|_| {
                    Ok(ParticipantSecurityConfig {
                        allow_unauthenticated_participants: false,
                        is_access_protected: true,
                        ..Default::default()
                    })
                })),
                get_datawriter_security_config_fn: Some(Box::new(|_, _, _, _| {
                    Ok(EndpointSecurityConfig {
                        parent: TopicSecurityConfig {
                            is_read_protected: true,
                            is_write_protected: true,
                            is_discovery_protected: false,
                            is_liveliness_protected: false,
                        },
                        ..Default::default()
                    })
                })),
                get_datareader_security_config_fn: Some(Box::new(|_, _, _, _| {
                    Ok(EndpointSecurityConfig {
                        parent: TopicSecurityConfig {
                            is_read_protected: true,
                            is_write_protected: true,
                            is_discovery_protected: false,
                            is_liveliness_protected: false,
                        },
                        ..Default::default()
                    })
                })),
                check_remote_datawriter_fn: Some(Box::new(|_, _, pub_data| {
                    if pub_data.user_data().value == b"revoked" {
                        Err(SecurityException::default())
                    } else {
                        Ok(())
                    }
                })),
                check_remote_datareader_fn: Some(Box::new(|_, _, sub_data| {
                    if sub_data.user_data().value == b"revoked" {
                        Err(SecurityException::default())
                    } else {
                        Ok(CheckRemoteDataReaderOut::default())
                    }
                })),
                ..Default::default()
            },
            authentication_plugin: StubAuthentication::default(),
            cryptographic_plugin: (),
        })
        .create()
        .unwrap();

    let participant2 = factory
        .participant_builder(domain_id)
        .security(DdsSecurityPlugins {
            access_control_plugin: StubAccessControl {
                get_participant_security_config_fn: Some(Box::new(|_| {
                    Ok(ParticipantSecurityConfig {
                        allow_unauthenticated_participants: false,
                        is_access_protected: true,
                        ..Default::default()
                    })
                })),
                ..Default::default()
            },
            authentication_plugin: StubAuthentication::default(),
            cryptographic_plugin: (),
        })
        .create()
        .unwrap();

    let topic1 = participant1
        .create_topic::<SecurityBehaviorTestMsg>(
            "EndpointQosRecheckTopic",
            "SecurityBehaviorTestMsg",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let pub1 = participant1
        .create_publisher(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let sub1 = participant1
        .create_subscriber(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let writer1 = pub1
        .create_datawriter::<SecurityBehaviorTestMsg>(
            &topic1,
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let reader1 = sub1
        .create_datareader::<SecurityBehaviorTestMsg>(
            &topic1,
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();

    let topic2 = participant2
        .create_topic::<SecurityBehaviorTestMsg>(
            "EndpointQosRecheckTopic",
            "SecurityBehaviorTestMsg",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let pub2 = participant2
        .create_publisher(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let sub2 = participant2
        .create_subscriber(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let writer2 = pub2
        .create_datawriter::<SecurityBehaviorTestMsg>(
            &topic2,
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let reader2 = sub2
        .create_datareader::<SecurityBehaviorTestMsg>(
            &topic2,
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();

    // Wait for both local + remote matches (len == 2 on each).
    let start = Instant::now();
    loop {
        if writer1.get_matched_subscriptions().unwrap().len() == 2
            && reader1.get_matched_publications().unwrap().len() == 2
        {
            break;
        }
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!("Initial endpoint matching timed out");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    // Revoke remote writer2 and remote reader2 via QoS updates.
    let mut dw_qos = DataWriterQos::default();
    dw_qos.user_data = UserDataQosPolicy {
        value: b"revoked".to_vec(),
    };
    writer2.set_qos(QosKind::Specific(dw_qos)).unwrap();

    let mut dr_qos = DataReaderQos::default();
    dr_qos.user_data = UserDataQosPolicy {
        value: b"revoked".to_vec(),
    };
    reader2.set_qos(QosKind::Specific(dr_qos)).unwrap();

    // Both remote endpoints should be unmatched on participant1 (leaving only local match == 1).
    let start = Instant::now();
    loop {
        if writer1.get_matched_subscriptions().unwrap().len() == 1
            && reader1.get_matched_publications().unwrap().len() == 1
        {
            break;
        }
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!("Remote endpoint QoS recheck unmatch timed out");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

#[test]
fn remote_datawriter_register_and_dispose_instance_checks_enforced_when_write_protected() {
    use dust_dds::infrastructure::{
        qos::{DataReaderQos, DataWriterQos},
        qos_policy::{HistoryQosPolicy, HistoryQosPolicyKind, ReliabilityQosPolicy},
        sample_info::InstanceStateKind,
        time::{Duration, DurationKind},
    };
    use std::sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    };

    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();
    let factory = DomainParticipantFactory::get_instance();
    let register_calls = Arc::new(AtomicUsize::new(0));
    let dispose_calls = Arc::new(AtomicUsize::new(0));
    let allow_dispose = Arc::new(AtomicBool::new(false));
    let allow_second_instance = Arc::new(AtomicBool::new(false));

    let reg_calls = register_calls.clone();
    let disp_calls = dispose_calls.clone();
    let allow_disp = allow_dispose.clone();
    let allow_inst2 = allow_second_instance.clone();

    let participant1 = factory
        .participant_builder(domain_id)
        .security(DdsSecurityPlugins {
            access_control_plugin: StubAccessControl {
                validate_remote_permissions_fn: Some(Box::new(|_, _| Ok(88))),
                get_participant_security_config_fn: Some(Box::new(|_| {
                    Ok(ParticipantSecurityConfig {
                        allow_unauthenticated_participants: false,
                        is_access_protected: true,
                        ..Default::default()
                    })
                })),
                get_datareader_security_config_fn: Some(Box::new(|_, _, _, _| {
                    Ok(EndpointSecurityConfig {
                        parent: TopicSecurityConfig {
                            is_read_protected: false,
                            is_write_protected: true,
                            is_discovery_protected: false,
                            is_liveliness_protected: false,
                        },
                        ..Default::default()
                    })
                })),
                check_remote_datawriter_register_instance_fn: Some(Box::new(
                    move |perm, reader, _, _| {
                        assert_eq!(*perm, 88);
                        assert_eq!(reader.topic_name(), "InstanceProtectedTopic");
                        let count = reg_calls.fetch_add(1, Ordering::SeqCst);
                        if count == 0 || allow_inst2.load(Ordering::SeqCst) {
                            Ok(())
                        } else {
                            Err(SecurityException::default())
                        }
                    },
                )),
                check_remote_datawriter_dispose_instance_fn: Some(Box::new(
                    move |perm, reader, _, _| {
                        assert_eq!(*perm, 88);
                        assert_eq!(reader.topic_name(), "InstanceProtectedTopic");
                        disp_calls.fetch_add(1, Ordering::SeqCst);
                        if allow_disp.load(Ordering::SeqCst) {
                            Ok(())
                        } else {
                            Err(SecurityException::default())
                        }
                    },
                )),
                ..Default::default()
            },
            authentication_plugin: StubAuthentication::default(),
            cryptographic_plugin: (),
        })
        .create()
        .unwrap();

    let participant2 = factory
        .participant_builder(domain_id)
        .security(DdsSecurityPlugins {
            access_control_plugin: StubAccessControl {
                get_participant_security_config_fn: Some(Box::new(|_| {
                    Ok(ParticipantSecurityConfig {
                        allow_unauthenticated_participants: false,
                        is_access_protected: true,
                        ..Default::default()
                    })
                })),
                ..Default::default()
            },
            authentication_plugin: StubAuthentication::default(),
            cryptographic_plugin: (),
        })
        .create()
        .unwrap();

    let topic1 = participant1
        .create_topic::<KeyedSecurityBehaviorTestMsg>(
            "InstanceProtectedTopic",
            "KeyedSecurityBehaviorTestMsg",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let sub1 = participant1
        .create_subscriber(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let mut reader_qos = DataReaderQos::default();
    reader_qos.reliability = ReliabilityQosPolicy {
        kind: ReliabilityQosPolicyKind::Reliable,
        max_blocking_time: DurationKind::Finite(Duration::new(1, 0)),
    };
    reader_qos.history = HistoryQosPolicy {
        kind: HistoryQosPolicyKind::KeepAll,
    };
    let reader1 = sub1
        .create_datareader::<KeyedSecurityBehaviorTestMsg>(
            &topic1,
            QosKind::Specific(reader_qos),
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();

    let topic2 = participant2
        .create_topic::<KeyedSecurityBehaviorTestMsg>(
            "InstanceProtectedTopic",
            "KeyedSecurityBehaviorTestMsg",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let pub2 = participant2
        .create_publisher(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let mut writer_qos = DataWriterQos::default();
    writer_qos.reliability = ReliabilityQosPolicy {
        kind: ReliabilityQosPolicyKind::Reliable,
        max_blocking_time: DurationKind::Finite(Duration::new(1, 0)),
    };
    writer_qos.history = HistoryQosPolicy {
        kind: HistoryQosPolicyKind::KeepAll,
    };
    let writer2 = pub2
        .create_datawriter::<KeyedSecurityBehaviorTestMsg>(
            &topic2,
            QosKind::Specific(writer_qos),
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();

    let start = Instant::now();
    loop {
        if reader1.get_matched_publications().unwrap().len() == 1
            && writer2.get_matched_subscriptions().unwrap().len() == 1
        {
            break;
        }
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!("Instance protection endpoint matching timed out");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    // 1. First sample for key id=1 -> allowed (register_calls becomes 1).
    writer2
        .write(KeyedSecurityBehaviorTestMsg { id: 1, value: 10 }, None)
        .unwrap();
    // 2. Second sample for key id=1 (ViewState::NotNew) -> must NOT invoke register check again.
    writer2
        .write(KeyedSecurityBehaviorTestMsg { id: 1, value: 20 }, None)
        .unwrap();

    let start = Instant::now();
    loop {
        let samples = reader1
            .read(10, ANY_SAMPLE_STATE, ANY_VIEW_STATE, ANY_INSTANCE_STATE)
            .unwrap_or_default();
        if samples.len() >= 2 {
            break;
        }
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!("Samples for allowed instance id=1 timed out");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert_eq!(register_calls.load(Ordering::SeqCst), 1);

    // 3. First sample for key id=2 -> denied by check_remote_datawriter_register_instance.
    writer2
        .write(KeyedSecurityBehaviorTestMsg { id: 2, value: 99 }, None)
        .unwrap();

    let start = Instant::now();
    while register_calls.load(Ordering::SeqCst) < 2 {
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!("check_remote_datawriter_register_instance was not called for id=2");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    std::thread::sleep(std::time::Duration::from_millis(100));
    let samples = reader1
        .read(10, ANY_SAMPLE_STATE, ANY_VIEW_STATE, ANY_INSTANCE_STATE)
        .unwrap_or_default();
    assert!(
        !samples
            .iter()
            .any(|s| s.data.as_ref().is_some_and(|d| d.id == 2))
    );

    // 4. Dispose key id=1 while check_remote_datawriter_dispose_instance returns Err -> ignored.
    writer2
        .dispose(KeyedSecurityBehaviorTestMsg { id: 1, value: 20 }, None)
        .unwrap();

    let start = Instant::now();
    while dispose_calls.load(Ordering::SeqCst) < 1 {
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!("check_remote_datawriter_dispose_instance was not called");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    std::thread::sleep(std::time::Duration::from_millis(100));
    let samples = reader1
        .read(10, ANY_SAMPLE_STATE, ANY_VIEW_STATE, ANY_INSTANCE_STATE)
        .unwrap_or_default();
    assert!(
        !samples
            .iter()
            .any(|s| s.sample_info.instance_state == InstanceStateKind::NotAliveDisposed)
    );

    // 5. Allow dispose and dispose key id=1 again -> delivered as NotAliveDisposed.
    allow_dispose.store(true, Ordering::SeqCst);
    writer2
        .dispose(KeyedSecurityBehaviorTestMsg { id: 1, value: 20 }, None)
        .unwrap();

    let start = Instant::now();
    loop {
        let samples = reader1
            .read(10, ANY_SAMPLE_STATE, ANY_VIEW_STATE, ANY_INSTANCE_STATE)
            .unwrap_or_default();
        if samples
            .iter()
            .any(|s| s.sample_info.instance_state == InstanceStateKind::NotAliveDisposed)
        {
            break;
        }
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!("Allowed dispose was not delivered");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(dispose_calls.load(Ordering::SeqCst) >= 2);
}

// ============================================================================
// Sections 9.8.9 (Key Generation) & 9.8.10 (Key Exchange) Security Behavior
// ============================================================================

fn handshake_auth_stub() -> StubAuthentication {
    use dust_dds::security::plugins::authentication::{
        BeginHandshakeRequestOut, ValidateRemoteIdentityOut, ValidationResult,
    };
    use dust_dds::security::types::{AuthRequestMessageToken, HandshakeMessageToken};

    StubAuthentication {
        validate_remote_identity_fn: Some(Box::new(|_, _, _, _| {
            ValidationResult::ValidationPendingHandshakeRequest(ValidateRemoteIdentityOut {
                remote_identity_handle: 7,
                local_auth_request_token: AuthRequestMessageToken::default(),
            })
        })),
        begin_handshake_request_fn: Some(Box::new(|_, _, _| {
            ValidationResult::ValidationOk(BeginHandshakeRequestOut {
                handshake_handle: 11,
                handshake_message_token: HandshakeMessageToken::default(),
            })
        })),
        ..Default::default()
    }
}

#[test]
fn volatile_builtin_endpoints_registered_with_builtin_endpoint_name_and_skip_key_exchange() {
    use dust_dds::security::plugins::cryptographic::{
        RegisterLocalDatareaderOut, RegisterLocalDatawriterOut,
    };
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    };

    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();
    let factory = DomainParticipantFactory::get_instance();

    let volatile_writer_registered = Arc::new(AtomicBool::new(false));
    let volatile_reader_registered = Arc::new(AtomicBool::new(false));
    let volatile_writer_handle = Arc::new(Mutex::new(None::<u64>));
    let volatile_reader_handle = Arc::new(Mutex::new(None::<u64>));
    let matched_volatile_reader = Arc::new(AtomicBool::new(false));
    let matched_volatile_writer = Arc::new(AtomicBool::new(false));
    let volatile_token_exchange_called = Arc::new(AtomicBool::new(false));

    let vwr = volatile_writer_registered.clone();
    let vwh = volatile_writer_handle.clone();
    let vrr = volatile_reader_registered.clone();
    let vrh = volatile_reader_handle.clone();
    let mvr = matched_volatile_reader.clone();
    let vwh_for_match = volatile_writer_handle.clone();
    let mvw = matched_volatile_writer.clone();
    let vrh_for_match = volatile_reader_handle.clone();
    let vte_w = volatile_token_exchange_called.clone();
    let vwh_for_tok = volatile_writer_handle.clone();
    let vte_r = volatile_token_exchange_called.clone();
    let vrh_for_tok = volatile_reader_handle.clone();

    let participant1 = factory
        .participant_builder(domain_id)
        .security(DdsSecurityPlugins {
            authentication_plugin: handshake_auth_stub(),
            access_control_plugin: StubAccessControl::default(),
            cryptographic_plugin: security_stubs::StubCryptographic {
                register_local_datawriter_fn: Some(Box::new(move |_, props, cfg, _| {
                    if props.iter().any(|p| {
                        p.name == "dds.sec.builtin_endpoint_name"
                            && p.value == "BuiltinParticipantVolatileMessageSecureWriter"
                    }) {
                        assert!(cfg.is_submessage_protected);
                        vwr.store(true, Ordering::SeqCst);
                        *vwh.lock().unwrap() = Some(1001);
                        Ok(RegisterLocalDatawriterOut {
                            datawriter_crypto_handle: 1001,
                            adjusted_algorithm_info: cfg.algorithm_info,
                        })
                    } else {
                        Ok(RegisterLocalDatawriterOut {
                            datawriter_crypto_handle: 1099,
                            adjusted_algorithm_info: cfg.algorithm_info,
                        })
                    }
                })),
                register_local_datareader_fn: Some(Box::new(move |_, props, cfg, _| {
                    if props.iter().any(|p| {
                        p.name == "dds.sec.builtin_endpoint_name"
                            && p.value == "BuiltinParticipantVolatileMessageSecureReader"
                    }) {
                        assert!(cfg.is_submessage_protected);
                        vrr.store(true, Ordering::SeqCst);
                        *vrh.lock().unwrap() = Some(2001);
                        Ok(RegisterLocalDatareaderOut {
                            datareader_crypto_handle: 2001,
                            adjusted_algorithm_info: cfg.algorithm_info,
                        })
                    } else {
                        Ok(RegisterLocalDatareaderOut {
                            datareader_crypto_handle: 2099,
                            adjusted_algorithm_info: cfg.algorithm_info,
                        })
                    }
                })),
                register_matched_remote_datareader_fn: Some(Box::new(
                    move |local_dw, _, relay_only| {
                        if Some(*local_dw) == *vwh_for_match.lock().unwrap() {
                            assert!(!relay_only);
                            mvr.store(true, Ordering::SeqCst);
                        }
                        Ok(3001)
                    },
                )),
                register_matched_remote_datawriter_fn: Some(Box::new(move |local_dr, _| {
                    if Some(*local_dr) == *vrh_for_match.lock().unwrap() {
                        mvw.store(true, Ordering::SeqCst);
                    }
                    Ok(4001)
                })),
                create_local_datawriter_crypto_tokens_fn: Some(Box::new(move |local_dw, _, _| {
                    if Some(*local_dw) == *vwh_for_tok.lock().unwrap() {
                        vte_w.store(true, Ordering::SeqCst);
                    }
                    Ok(Vec::new())
                })),
                create_local_datareader_crypto_tokens_fn: Some(Box::new(move |local_dr, _, _| {
                    if Some(*local_dr) == *vrh_for_tok.lock().unwrap() {
                        vte_r.store(true, Ordering::SeqCst);
                    }
                    Ok(Vec::new())
                })),
                ..Default::default()
            },
        })
        .create()
        .unwrap();

    assert!(volatile_writer_registered.load(Ordering::SeqCst));
    assert!(volatile_reader_registered.load(Ordering::SeqCst));

    let _participant2 = factory
        .participant_builder(domain_id)
        .security(DdsSecurityPlugins {
            authentication_plugin: handshake_auth_stub(),
            access_control_plugin: StubAccessControl::default(),
            cryptographic_plugin: security_stubs::StubCryptographic::default(),
        })
        .create()
        .unwrap();

    let start = Instant::now();
    while !(matched_volatile_reader.load(Ordering::SeqCst)
        && matched_volatile_writer.load(Ordering::SeqCst))
    {
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!("Volatile builtin endpoints were not matched with remote participant");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    std::thread::sleep(std::time::Duration::from_millis(150));
    assert!(
        !volatile_token_exchange_called.load(Ordering::SeqCst),
        "Volatile builtin endpoints must never invoke create_local_*_crypto_tokens (9.8.9.1)"
    );
    drop(participant1);
}

#[test]
fn remote_participant_crypto_registered_on_auth_and_unregistered_on_removal() {
    use dust_dds::security::plugins::cryptographic::RegisterLocalParticipantOut;
    use std::sync::{Arc, Mutex};

    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();
    let factory = DomainParticipantFactory::get_instance();

    let registered_remote_from_local = Arc::new(Mutex::new(None::<u64>));
    let unregistered_participants = Arc::new(Mutex::new(Vec::<u64>::new()));

    let reg_clone = registered_remote_from_local.clone();
    let unreg_clone = unregistered_participants.clone();

    let participant1 = factory
        .participant_builder(domain_id)
        .security(DdsSecurityPlugins {
            authentication_plugin: handshake_auth_stub(),
            access_control_plugin: StubAccessControl::default(),
            cryptographic_plugin: security_stubs::StubCryptographic {
                register_local_participant_fn: Some(Box::new(|_, cfg| {
                    Ok(RegisterLocalParticipantOut {
                        participant_crypto_handle: 100,
                        adjusted_algorithm_info: cfg.algorithm_info,
                    })
                })),
                register_matched_remote_participant_fn: Some(Box::new(move |local_handle| {
                    *reg_clone.lock().unwrap() = Some(*local_handle);
                    Ok(200)
                })),
                unregister_participant_fn: Some(Box::new(move |handle| {
                    unreg_clone.lock().unwrap().push(handle);
                    Ok(())
                })),
                ..Default::default()
            },
        })
        .create()
        .unwrap();

    let participant2 = factory
        .participant_builder(domain_id)
        .security(DdsSecurityPlugins {
            authentication_plugin: handshake_auth_stub(),
            access_control_plugin: StubAccessControl::default(),
            cryptographic_plugin: security_stubs::StubCryptographic::default(),
        })
        .create()
        .unwrap();

    let start = Instant::now();
    while registered_remote_from_local.lock().unwrap().is_none() {
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!("register_matched_remote_participant was not called");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert_eq!(*registered_remote_from_local.lock().unwrap(), Some(100));

    // Delete participant2 -> participant1 must unregister remote participant handle 200.
    factory.delete_participant(&participant2).unwrap();
    let start = Instant::now();
    while !unregistered_participants.lock().unwrap().contains(&200) {
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!("unregister_participant(200) was not called on remote participant deletion");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    // Delete participant1 -> must unregister local participant handle 100.
    factory.delete_participant(&participant1).unwrap();
    assert!(unregistered_participants.lock().unwrap().contains(&100));
}

#[test]
fn builtin_secure_endpoints_registered_according_to_discovery_and_liveliness_protection() {
    use dust_dds::security::builtin_constants::{
        ENTITYID_P2P_BUILTIN_PARTICIPANT_MESSAGE_SECURE_READER,
        ENTITYID_P2P_BUILTIN_PARTICIPANT_MESSAGE_SECURE_WRITER,
        ENTITYID_SEDP_BUILTIN_PUBLICATIONS_SECURE_READER,
        ENTITYID_SEDP_BUILTIN_PUBLICATIONS_SECURE_WRITER,
        ENTITYID_SEDP_BUILTIN_SUBSCRIPTIONS_SECURE_READER,
        ENTITYID_SEDP_BUILTIN_SUBSCRIPTIONS_SECURE_WRITER,
        ENTITYID_SPDP_RELIABLE_BUILTIN_PARTICIPANT_SECURE_READER,
        ENTITYID_SPDP_RELIABLE_BUILTIN_PARTICIPANT_SECURE_WRITER,
    };
    use dust_dds::security::plugins::cryptographic::{
        RegisterLocalDatareaderOut, RegisterLocalDatawriterOut,
    };
    use dust_dds::transport::types::EntityId;
    use std::sync::{Arc, Mutex};

    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();
    let factory = DomainParticipantFactory::get_instance();

    // Case 1: discovery=false, liveliness=false -> only volatile writer/reader registered.
    let writers_unprotected = Arc::new(Mutex::new(Vec::<EntityId>::new()));
    let readers_unprotected = Arc::new(Mutex::new(Vec::<EntityId>::new()));
    let wu = writers_unprotected.clone();
    let ru = readers_unprotected.clone();

    let p_unprot = factory
        .participant_builder(domain_id)
        .security(DdsSecurityPlugins {
            authentication_plugin: StubAuthentication::default(),
            access_control_plugin: StubAccessControl {
                get_participant_security_config_fn: Some(Box::new(|_| {
                    Ok(ParticipantSecurityConfig {
                        is_discovery_protected: false,
                        is_liveliness_protected: false,
                        ..Default::default()
                    })
                })),
                ..Default::default()
            },
            cryptographic_plugin: security_stubs::StubCryptographic {
                register_local_datawriter_fn: Some(Box::new(move |_, _, cfg, guid| {
                    wu.lock().unwrap().push(guid.entity_id());
                    Ok(RegisterLocalDatawriterOut {
                        datawriter_crypto_handle: 1,
                        adjusted_algorithm_info: cfg.algorithm_info,
                    })
                })),
                register_local_datareader_fn: Some(Box::new(move |_, _, cfg, guid| {
                    ru.lock().unwrap().push(guid.entity_id());
                    Ok(RegisterLocalDatareaderOut {
                        datareader_crypto_handle: 2,
                        adjusted_algorithm_info: cfg.algorithm_info,
                    })
                })),
                ..Default::default()
            },
        })
        .create()
        .unwrap();

    assert_eq!(writers_unprotected.lock().unwrap().len(), 1);
    assert_eq!(readers_unprotected.lock().unwrap().len(), 1);
    factory.delete_participant(&p_unprot).unwrap();

    // Case 2: discovery=true, liveliness=true -> discovery + liveliness + volatile registered.
    let writers_protected = Arc::new(Mutex::new(Vec::<EntityId>::new()));
    let readers_protected = Arc::new(Mutex::new(Vec::<EntityId>::new()));
    let wp = writers_protected.clone();
    let rp = readers_protected.clone();

    let p_prot = factory
        .participant_builder(domain_id)
        .security(DdsSecurityPlugins {
            authentication_plugin: StubAuthentication::default(),
            access_control_plugin: StubAccessControl {
                get_participant_security_config_fn: Some(Box::new(|_| {
                    Ok(ParticipantSecurityConfig {
                        is_discovery_protected: true,
                        is_liveliness_protected: true,
                        ..Default::default()
                    })
                })),
                ..Default::default()
            },
            cryptographic_plugin: security_stubs::StubCryptographic {
                register_local_datawriter_fn: Some(Box::new(move |_, _, cfg, guid| {
                    wp.lock().unwrap().push(guid.entity_id());
                    Ok(RegisterLocalDatawriterOut {
                        datawriter_crypto_handle: 1,
                        adjusted_algorithm_info: cfg.algorithm_info,
                    })
                })),
                register_local_datareader_fn: Some(Box::new(move |_, _, cfg, guid| {
                    rp.lock().unwrap().push(guid.entity_id());
                    Ok(RegisterLocalDatareaderOut {
                        datareader_crypto_handle: 2,
                        adjusted_algorithm_info: cfg.algorithm_info,
                    })
                })),
                ..Default::default()
            },
        })
        .create()
        .unwrap();

    let w_ids = writers_protected.lock().unwrap();
    let r_ids = readers_protected.lock().unwrap();
    assert!(w_ids.contains(&ENTITYID_SPDP_RELIABLE_BUILTIN_PARTICIPANT_SECURE_WRITER));
    assert!(w_ids.contains(&ENTITYID_SEDP_BUILTIN_PUBLICATIONS_SECURE_WRITER));
    assert!(w_ids.contains(&ENTITYID_SEDP_BUILTIN_SUBSCRIPTIONS_SECURE_WRITER));
    assert!(w_ids.contains(&ENTITYID_P2P_BUILTIN_PARTICIPANT_MESSAGE_SECURE_WRITER));
    assert!(r_ids.contains(&ENTITYID_SPDP_RELIABLE_BUILTIN_PARTICIPANT_SECURE_READER));
    assert!(r_ids.contains(&ENTITYID_SEDP_BUILTIN_PUBLICATIONS_SECURE_READER));
    assert!(r_ids.contains(&ENTITYID_SEDP_BUILTIN_SUBSCRIPTIONS_SECURE_READER));
    assert!(r_ids.contains(&ENTITYID_P2P_BUILTIN_PARTICIPANT_MESSAGE_SECURE_READER));
    drop(w_ids);
    drop(r_ids);
    factory.delete_participant(&p_prot).unwrap();
}

#[test]
fn application_endpoints_crypto_registration_properties_and_relay_only() {
    use dust_dds::infrastructure::{qos::DataWriterQos, qos_policy::PropertyQosPolicy};
    use dust_dds::rtps::types::Property;
    use dust_dds::security::plugins::access_control::CheckRemoteDataReaderOut;
    use dust_dds::security::plugins::cryptographic::RegisterLocalDatawriterOut;
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    };

    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();
    let factory = DomainParticipantFactory::get_instance();

    let user_writer_reg_props = Arc::new(Mutex::new(Vec::<Vec<Property>>::new()));
    let matched_relay_only = Arc::new(Mutex::new(None::<bool>));
    let unregistered_writers = Arc::new(Mutex::new(Vec::<u64>::new()));
    let unregistered_readers = Arc::new(Mutex::new(Vec::<u64>::new()));
    let next_dw_handle = Arc::new(AtomicUsize::new(500));

    let uwp = user_writer_reg_props.clone();
    let ndh = next_dw_handle.clone();
    let mro = matched_relay_only.clone();
    let unw = unregistered_writers.clone();
    let unr = unregistered_readers.clone();

    let participant1 = factory
        .participant_builder(domain_id)
        .security(DdsSecurityPlugins {
            authentication_plugin: handshake_auth_stub(),
            access_control_plugin: StubAccessControl {
                get_participant_security_config_fn: Some(Box::new(|_| {
                    Ok(ParticipantSecurityConfig {
                        is_access_protected: true,
                        ..Default::default()
                    })
                })),
                get_datawriter_security_config_fn: Some(Box::new(|_, topic_name, _, _| {
                    if topic_name == "ProtectedAppTopic" {
                        Ok(EndpointSecurityConfig {
                            parent: TopicSecurityConfig {
                                is_read_protected: true,
                                ..Default::default()
                            },
                            is_submessage_protected: true,
                            ac_endpoint_properties: vec![Property {
                                name: "dds.sec.crypto.ac_prop".into(),
                                value: "from_ac".into(),
                                propagate: false,
                            }],
                            ..Default::default()
                        })
                    } else {
                        Ok(EndpointSecurityConfig::default())
                    }
                })),
                check_remote_datareader_fn: Some(Box::new(|_, _, _| {
                    Ok(CheckRemoteDataReaderOut { relay_only: true })
                })),
                ..Default::default()
            },
            cryptographic_plugin: security_stubs::StubCryptographic {
                register_local_datawriter_fn: Some(Box::new(move |_, props, cfg, guid| {
                    let is_user = guid.entity_id().entity_kind() == 0x02
                        || guid.entity_id().entity_kind() == 0x03;
                    let h = if is_user {
                        uwp.lock().unwrap().push(props.to_vec());
                        ndh.fetch_add(1, Ordering::SeqCst) as u64
                    } else {
                        10
                    };
                    Ok(RegisterLocalDatawriterOut {
                        datawriter_crypto_handle: h,
                        adjusted_algorithm_info: cfg.algorithm_info,
                    })
                })),
                register_matched_remote_datareader_fn: Some(Box::new(
                    move |local_dw, _, relay_only| {
                        if *local_dw == 500 {
                            *mro.lock().unwrap() = Some(relay_only);
                            return Ok(600);
                        }
                        Ok(699)
                    },
                )),
                unregister_datawriter_fn: Some(Box::new(move |h| {
                    unw.lock().unwrap().push(h);
                    Ok(())
                })),
                unregister_datareader_fn: Some(Box::new(move |h| {
                    unr.lock().unwrap().push(h);
                    Ok(())
                })),
                ..Default::default()
            },
        })
        .create()
        .unwrap();

    let participant2 = factory
        .participant_builder(domain_id)
        .security(DdsSecurityPlugins {
            authentication_plugin: handshake_auth_stub(),
            access_control_plugin: StubAccessControl {
                get_participant_security_config_fn: Some(Box::new(|_| {
                    Ok(ParticipantSecurityConfig {
                        is_access_protected: true,
                        ..Default::default()
                    })
                })),
                get_datareader_security_config_fn: Some(Box::new(|_, topic_name, _, _| {
                    if topic_name == "ProtectedAppTopic" {
                        Ok(EndpointSecurityConfig {
                            parent: TopicSecurityConfig {
                                is_read_protected: true,
                                ..Default::default()
                            },
                            is_submessage_protected: true,
                            ..Default::default()
                        })
                    } else {
                        Ok(EndpointSecurityConfig::default())
                    }
                })),
                ..Default::default()
            },
            cryptographic_plugin: security_stubs::StubCryptographic::default(),
        })
        .create()
        .unwrap();

    // Unprotected topic writer -> must NOT call register_local_datawriter.
    let unprot_topic = participant1
        .create_topic::<SecurityBehaviorTestMsg>(
            "UnprotectedAppTopic",
            "SecurityBehaviorTestMsg",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let pub1 = participant1
        .create_publisher(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let _unprot_writer = pub1
        .create_datawriter::<SecurityBehaviorTestMsg>(
            &unprot_topic,
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    assert!(user_writer_reg_props.lock().unwrap().is_empty());

    // Protected topic writer -> passes only dds.sec.crypto.* + ac_endpoint_properties.
    let prot_topic1 = participant1
        .create_topic::<SecurityBehaviorTestMsg>(
            "ProtectedAppTopic",
            "SecurityBehaviorTestMsg",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let dw_qos = DataWriterQos {
        property: PropertyQosPolicy {
            value: vec![
                Property {
                    name: "dds.sec.crypto.custom".into(),
                    value: "ok".into(),
                    propagate: false,
                },
                Property {
                    name: "other.non_crypto.prop".into(),
                    value: "filtered_out".into(),
                    propagate: false,
                },
            ],
            binary_value: Vec::new(),
        },
        ..Default::default()
    };
    let prot_writer = pub1
        .create_datawriter::<SecurityBehaviorTestMsg>(
            &prot_topic1,
            QosKind::Specific(dw_qos),
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();

    {
        let recorded = user_writer_reg_props.lock().unwrap();
        assert_eq!(recorded.len(), 1);
        assert!(
            recorded[0]
                .iter()
                .any(|p| p.name == "dds.sec.crypto.custom")
        );
        assert!(
            recorded[0]
                .iter()
                .any(|p| p.name == "dds.sec.crypto.ac_prop")
        );
        assert!(
            !recorded[0]
                .iter()
                .any(|p| p.name == "other.non_crypto.prop")
        );
    }

    // Create matching remote DataReader on participant2 -> verify relay_only == true.
    let prot_topic2 = participant2
        .create_topic::<SecurityBehaviorTestMsg>(
            "ProtectedAppTopic",
            "SecurityBehaviorTestMsg",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let sub2 = participant2
        .create_subscriber(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let _reader2 = sub2
        .create_datareader::<SecurityBehaviorTestMsg>(
            &prot_topic2,
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();

    let start = Instant::now();
    while matched_relay_only.lock().unwrap().is_none() {
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!("register_matched_remote_datareader was not called for protected writer");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert_eq!(*matched_relay_only.lock().unwrap(), Some(true));

    // Delete local writer -> must unregister matched remote reader (600) and local writer (500).
    pub1.delete_datawriter(&prot_writer).unwrap();
    assert!(unregistered_readers.lock().unwrap().contains(&600));
    assert!(unregistered_writers.lock().unwrap().contains(&500));
}

#[test]
fn participant_crypto_tokens_exchanged_over_volatile_secure_topic() {
    use dust_dds::security::plugins::cryptographic::RegisterLocalParticipantOut;
    use dust_dds::security::types::{CryptoToken, DataHolder};
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    };

    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();
    let factory = DomainParticipantFactory::get_instance();

    let returned_tokens = Arc::new(AtomicBool::new(false));
    let received_on_p2 = Arc::new(Mutex::new(None::<(u64, u64, String)>));

    let ret_clone = returned_tokens.clone();
    let recv_clone = received_on_p2.clone();

    let _participant1 = factory
        .participant_builder(domain_id)
        .security(DdsSecurityPlugins {
            authentication_plugin: handshake_auth_stub(),
            access_control_plugin: StubAccessControl {
                get_participant_security_config_fn: Some(Box::new(|_| {
                    Ok(ParticipantSecurityConfig {
                        is_rtps_axk_protected: true,
                        ..Default::default()
                    })
                })),
                ..Default::default()
            },
            cryptographic_plugin: security_stubs::StubCryptographic {
                register_local_participant_fn: Some(Box::new(|_, cfg| {
                    Ok(RegisterLocalParticipantOut {
                        participant_crypto_handle: 10,
                        adjusted_algorithm_info: cfg.algorithm_info,
                    })
                })),
                register_matched_remote_participant_fn: Some(Box::new(|_| Ok(20))),
                create_local_participant_crypto_tokens_fn: Some(Box::new(
                    |local_h, remote_h, rev| {
                        assert_eq!(*local_h, 10);
                        assert_eq!(*remote_h, 20);
                        assert_eq!(rev, 0);
                        Ok(vec![CryptoToken(DataHolder {
                            class_id: "test.participant.crypto.token.p1".into(),
                            properties: Vec::new(),
                            binary_properties: Vec::new(),
                        })])
                    },
                )),
                return_crypto_tokens_fn: Some(Box::new(move |tokens| {
                    if tokens
                        .iter()
                        .any(|t| t.0.class_id == "test.participant.crypto.token.p1")
                    {
                        ret_clone.store(true, Ordering::SeqCst);
                    }
                    Ok(())
                })),
                ..Default::default()
            },
        })
        .create()
        .unwrap();

    let _participant2 = factory
        .participant_builder(domain_id)
        .security(DdsSecurityPlugins {
            authentication_plugin: handshake_auth_stub(),
            access_control_plugin: StubAccessControl {
                get_participant_security_config_fn: Some(Box::new(|_| {
                    Ok(ParticipantSecurityConfig {
                        is_rtps_axk_protected: true,
                        ..Default::default()
                    })
                })),
                ..Default::default()
            },
            cryptographic_plugin: security_stubs::StubCryptographic {
                register_local_participant_fn: Some(Box::new(|_, cfg| {
                    Ok(RegisterLocalParticipantOut {
                        participant_crypto_handle: 30,
                        adjusted_algorithm_info: cfg.algorithm_info,
                    })
                })),
                register_matched_remote_participant_fn: Some(Box::new(|_| Ok(40))),
                set_remote_participant_crypto_tokens_fn: Some(Box::new(
                    move |local_h, remote_h, tokens| {
                        if let Some(tok) = tokens.first() {
                            *recv_clone.lock().unwrap() =
                                Some((*local_h, *remote_h, tok.0.class_id.clone()));
                        }
                        Ok(())
                    },
                )),
                ..Default::default()
            },
        })
        .create()
        .unwrap();

    let start = Instant::now();
    while received_on_p2.lock().unwrap().is_none() {
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!("set_remote_participant_crypto_tokens was not called on participant2");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    assert_eq!(
        *received_on_p2.lock().unwrap(),
        Some((30, 40, "test.participant.crypto.token.p1".to_string()))
    );
    assert!(returned_tokens.load(Ordering::SeqCst));
}

#[test]
fn datawriter_and_datareader_crypto_tokens_exchanged_per_protection_rules() {
    use dust_dds::security::plugins::cryptographic::{
        RegisterLocalDatareaderOut, RegisterLocalDatawriterOut,
    };
    use dust_dds::security::types::{CryptoToken, DataHolder};
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    };

    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();
    let factory = DomainParticipantFactory::get_instance();

    let received_dw_tokens_on_p2 = Arc::new(Mutex::new(None::<(u64, u64, String)>));
    let received_dr_tokens_on_p1 = Arc::new(Mutex::new(None::<(u64, u64, String)>));
    let payload_only_dr_created_tokens = Arc::new(AtomicBool::new(false));

    let recv_dw = received_dw_tokens_on_p2.clone();
    let recv_dr = received_dr_tokens_on_p1.clone();
    let payload_dr_tok = payload_only_dr_created_tokens.clone();

    let participant1 = factory
        .participant_builder(domain_id)
        .security(DdsSecurityPlugins {
            authentication_plugin: handshake_auth_stub(),
            access_control_plugin: StubAccessControl {
                get_datawriter_security_config_fn: Some(Box::new(|_, topic_name, _, _| {
                    if topic_name == "SubmsgProtectedTopic" {
                        Ok(EndpointSecurityConfig {
                            is_submessage_protected: true,
                            ..Default::default()
                        })
                    } else if topic_name == "PayloadOnlyTopic" {
                        Ok(EndpointSecurityConfig {
                            is_payload_protected: true,
                            ..Default::default()
                        })
                    } else {
                        Ok(EndpointSecurityConfig::default())
                    }
                })),
                ..Default::default()
            },
            cryptographic_plugin: security_stubs::StubCryptographic {
                register_local_datawriter_fn: Some(Box::new(|_, _, cfg, guid| {
                    let is_user = guid.entity_id().entity_kind() == 0x02
                        || guid.entity_id().entity_kind() == 0x03;
                    let handle = if is_user {
                        if cfg.is_submessage_protected {
                            701
                        } else {
                            702
                        }
                    } else {
                        10
                    };
                    Ok(RegisterLocalDatawriterOut {
                        datawriter_crypto_handle: handle,
                        adjusted_algorithm_info: cfg.algorithm_info,
                    })
                })),
                register_matched_remote_datareader_fn: Some(Box::new(|local_dw, _, _| {
                    Ok(match *local_dw {
                        701 => 801,
                        702 => 802,
                        _ => 899,
                    })
                })),
                create_local_datawriter_crypto_tokens_fn: Some(Box::new(|local_dw, _, _| {
                    let cid = match *local_dw {
                        701 => "dw.submsg.token",
                        702 => "dw.payload.token",
                        _ => "dw.other",
                    };
                    Ok(vec![CryptoToken(DataHolder {
                        class_id: cid.into(),
                        properties: Vec::new(),
                        binary_properties: Vec::new(),
                    })])
                })),
                set_remote_datareader_crypto_tokens_fn: Some(Box::new(
                    move |remote_dr, local_dw, tokens| {
                        if *local_dw == 701 {
                            if let Some(tok) = tokens.first() {
                                *recv_dr.lock().unwrap() =
                                    Some((*remote_dr, *local_dw, tok.0.class_id.clone()));
                            }
                        }
                        Ok(())
                    },
                )),
                ..Default::default()
            },
        })
        .create()
        .unwrap();

    let participant2 = factory
        .participant_builder(domain_id)
        .security(DdsSecurityPlugins {
            authentication_plugin: handshake_auth_stub(),
            access_control_plugin: StubAccessControl {
                get_datareader_security_config_fn: Some(Box::new(|_, topic_name, _, _| {
                    if topic_name == "SubmsgProtectedTopic" {
                        Ok(EndpointSecurityConfig {
                            is_submessage_protected: true,
                            ..Default::default()
                        })
                    } else if topic_name == "PayloadOnlyTopic" {
                        Ok(EndpointSecurityConfig {
                            is_payload_protected: true,
                            ..Default::default()
                        })
                    } else {
                        Ok(EndpointSecurityConfig::default())
                    }
                })),
                ..Default::default()
            },
            cryptographic_plugin: security_stubs::StubCryptographic {
                register_local_datareader_fn: Some(Box::new(|_, _, cfg, guid| {
                    let is_user = guid.entity_id().entity_kind() == 0x04
                        || guid.entity_id().entity_kind() == 0x07;
                    let handle = if is_user {
                        if cfg.is_submessage_protected {
                            901
                        } else {
                            902
                        }
                    } else {
                        20
                    };
                    Ok(RegisterLocalDatareaderOut {
                        datareader_crypto_handle: handle,
                        adjusted_algorithm_info: cfg.algorithm_info,
                    })
                })),
                register_matched_remote_datawriter_fn: Some(Box::new(|local_dr, _| {
                    Ok(match *local_dr {
                        901 => 951,
                        902 => 952,
                        _ => 999,
                    })
                })),
                create_local_datareader_crypto_tokens_fn: Some(Box::new(move |local_dr, _, _| {
                    if *local_dr == 902 {
                        payload_dr_tok.store(true, Ordering::SeqCst);
                    }
                    Ok(vec![CryptoToken(DataHolder {
                        class_id: "dr.submsg.token".into(),
                        properties: Vec::new(),
                        binary_properties: Vec::new(),
                    })])
                })),
                set_remote_datawriter_crypto_tokens_fn: Some(Box::new(
                    move |remote_dw, local_dr, tokens| {
                        if *local_dr == 901 {
                            if let Some(tok) = tokens.first() {
                                *recv_dw.lock().unwrap() =
                                    Some((*remote_dw, *local_dr, tok.0.class_id.clone()));
                            }
                        }
                        Ok(())
                    },
                )),
                ..Default::default()
            },
        })
        .create()
        .unwrap();

    // 1. Submessage-protected topic: BOTH DataWriter and DataReader exchange crypto tokens.
    let t1_sub = participant1
        .create_topic::<SecurityBehaviorTestMsg>(
            "SubmsgProtectedTopic",
            "SecurityBehaviorTestMsg",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let pub1 = participant1
        .create_publisher(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let _w1_sub = pub1
        .create_datawriter::<SecurityBehaviorTestMsg>(
            &t1_sub,
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();

    let t2_sub = participant2
        .create_topic::<SecurityBehaviorTestMsg>(
            "SubmsgProtectedTopic",
            "SecurityBehaviorTestMsg",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let sub2 = participant2
        .create_subscriber(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let _r2_sub = sub2
        .create_datareader::<SecurityBehaviorTestMsg>(
            &t2_sub,
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();

    // 2. Payload-only-protected topic: DataReader must NOT call create_local_datareader_crypto_tokens (9.8.10.3).
    let t1_pay = participant1
        .create_topic::<SecurityBehaviorTestMsg>(
            "PayloadOnlyTopic",
            "SecurityBehaviorTestMsg",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let w1_pay = pub1
        .create_datawriter::<SecurityBehaviorTestMsg>(
            &t1_pay,
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();

    let t2_pay = participant2
        .create_topic::<SecurityBehaviorTestMsg>(
            "PayloadOnlyTopic",
            "SecurityBehaviorTestMsg",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let r2_pay = sub2
        .create_datareader::<SecurityBehaviorTestMsg>(
            &t2_pay,
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();

    let start = Instant::now();
    loop {
        if received_dw_tokens_on_p2.lock().unwrap().is_some()
            && received_dr_tokens_on_p1.lock().unwrap().is_some()
            && w1_pay.get_matched_subscriptions().unwrap().len() == 1
            && r2_pay.get_matched_publications().unwrap().len() == 1
        {
            break;
        }
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!("Endpoint crypto token exchange timed out");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    assert_eq!(
        *received_dw_tokens_on_p2.lock().unwrap(),
        Some((951, 901, "dw.submsg.token".to_string()))
    );
    assert_eq!(
        *received_dr_tokens_on_p1.lock().unwrap(),
        Some((801, 701, "dr.submsg.token".to_string()))
    );
    std::thread::sleep(std::time::Duration::from_millis(150));
    assert!(
        !payload_only_dr_created_tokens.load(Ordering::SeqCst),
        "Payload-only DataReader must not call create_local_datareader_crypto_tokens (9.8.10.3)"
    );
}
