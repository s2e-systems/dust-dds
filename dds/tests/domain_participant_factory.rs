use dust_dds::{
    domain::domain_participant_factory::DomainParticipantFactory,
    infrastructure::{
        configuration::DustDdsConfigurationBuilder,
        error::DdsError,
        listener::NO_LISTENER,
        qos::{DomainParticipantQos, QosKind},
        qos_policy::UserDataQosPolicy,
        status::NO_STATUS,
        type_support::DdsType,
    },
};

mod domain_id_generator;
use domain_id_generator::TEST_DOMAIN_ID_GENERATOR;

#[derive(Debug, PartialEq, DdsType)]
struct KeyedData {
    #[dust_dds(key)]
    id: u8,
    value: u8,
}

#[test]
fn default_participant_qos() {
    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();
    let domain_participant_factory = DomainParticipantFactory::get_instance();

    let user_data = vec![1, 2, 3];
    let qos = DomainParticipantQos {
        user_data: UserDataQosPolicy {
            value: user_data.clone(),
        },
        ..Default::default()
    };

    domain_participant_factory
        .set_default_participant_qos(QosKind::Specific(qos))
        .unwrap();

    let participant = domain_participant_factory
        .create_participant(domain_id, QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();

    domain_participant_factory
        .set_default_participant_qos(QosKind::Default)
        .unwrap();

    assert_eq!(participant.get_qos().unwrap().user_data.value, user_data);
}

#[test]
fn create_delete_participant() {
    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();
    let domain_participant_factory = DomainParticipantFactory::get_instance();
    let participant = domain_participant_factory
        .create_participant(domain_id, QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    assert!(
        domain_participant_factory
            .delete_participant(&participant)
            .is_ok()
    )
}

#[test]
fn not_allowed_to_delete_participant_with_entities() {
    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();
    let domain_participant_factory = DomainParticipantFactory::get_instance();
    let participant = domain_participant_factory
        .create_participant(domain_id, QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let topic = participant
        .create_topic::<KeyedData>(
            "Test",
            "KeyedData",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .expect("Error creating topic");
    let subscriber = participant
        .create_subscriber(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let _datareader = subscriber
        .create_datareader::<KeyedData>(&topic, QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();

    let publisher = participant
        .create_publisher(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let _datawriter = publisher
        .create_datawriter::<KeyedData>(&topic, QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();

    assert!(
        domain_participant_factory
            .delete_participant(&participant)
            .is_err()
    );
}

#[test]
fn allowed_to_delete_participant_after_delete_contained_entities() {
    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();
    let domain_participant_factory = DomainParticipantFactory::get_instance();
    let participant = domain_participant_factory
        .create_participant(domain_id, QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let topic = participant
        .create_topic::<KeyedData>(
            "Test",
            "KeyedData",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .expect("Error creating topic");
    let subscriber = participant
        .create_subscriber(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let _datareader = subscriber
        .create_datareader::<KeyedData>(&topic, QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();

    let publisher = participant
        .create_publisher(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let _datawriter = publisher
        .create_datawriter::<KeyedData>(&topic, QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();

    participant.delete_contained_entities().unwrap();

    assert!(
        domain_participant_factory
            .delete_participant(&participant)
            .is_ok()
    );
}

#[test]
fn participants_with_different_domain_tag_configurations_should_not_discover_each_other() {
    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();
    let factory = DomainParticipantFactory::get_instance();

    let config_a = DustDdsConfigurationBuilder::new()
        .domain_tag("tag_a".to_string())
        .build()
        .unwrap();
    let config_b = DustDdsConfigurationBuilder::new()
        .domain_tag("tag_b".to_string())
        .build()
        .unwrap();

    let participant_a1 = factory
        .participant_builder(domain_id)
        .configuration(config_a.clone())
        .create()
        .unwrap();
    let participant_a2 = factory
        .participant_builder(domain_id)
        .configuration(config_a)
        .create()
        .unwrap();
    let participant_b = factory
        .participant_builder(domain_id)
        .configuration(config_b)
        .create()
        .unwrap();

    let start = std::time::Instant::now();
    loop {
        if participant_a1.get_discovered_participants().unwrap().len() == 2
            && participant_a2.get_discovered_participants().unwrap().len() == 2
            && !participant_b
                .get_discovered_participants()
                .unwrap()
                .is_empty()
        {
            break;
        }
        assert!(
            start.elapsed() < std::time::Duration::from_secs(5),
            "Participants with matching domain_tag did not discover each other"
        );
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    assert_eq!(
        participant_b.get_discovered_participants().unwrap().len(),
        1
    );
}

#[test]
fn get_custom_instance_after_initialization_returns_precondition_not_met() {
    let _factory = DomainParticipantFactory::get_instance();
    let result = DomainParticipantFactory::get_custom_instance(Default::default());
    assert!(matches!(result, Err(DdsError::PreconditionNotMet(_))));
}
