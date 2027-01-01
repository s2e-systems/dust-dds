mod domain_id_generator;

use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, channel::Channel};
use std::sync::Arc;

use dust_dds::{
    dds_async::domain_participant_factory::DomainParticipantFactoryAsync,
    domain::domain_participant::DomainParticipant,
    infrastructure::{
        configuration::DustDdsConfigurationBuilder, listener::NO_LISTENER, qos::QosKind,
        status::NO_STATUS,
    },
    rtps_messages::{
        overall_structure::RtpsMessageWrite,
        submessage_elements::{Data, ParameterList},
        submessages::data::DataSubmessage,
    },
    transport::{
        interface::{RtpsParticipant, Transport, Write},
        types::{
            BUILT_IN_WRITER_WITH_KEY, ENTITYID_PARTICIPANT, ENTITYID_UNKNOWN, EntityId, Guid,
            Locator, TransportHandle,
        },
    },
};

use domain_id_generator::TEST_DOMAIN_ID_GENERATOR;

struct MockWriter;

impl Write for MockWriter {
    fn write(&mut self, _buf: &[u8]) {}
    fn flush(&mut self) {}
}

struct MockTransport {
    receive_channel: Arc<Channel<CriticalSectionRawMutex, (TransportHandle, Vec<u8>), 256>>,
    receive_buffer: Vec<u8>,
}

impl MockTransport {
    fn new(
        receive_channel: Arc<Channel<CriticalSectionRawMutex, (TransportHandle, Vec<u8>), 256>>,
    ) -> Self {
        Self {
            receive_channel,
            receive_buffer: Vec::new(),
        }
    }
}

impl RtpsParticipant for MockTransport {
    type Writer<'a> = MockWriter;

    fn guid(&self) -> Guid {
        Guid::new([1; 12], ENTITYID_PARTICIPANT)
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
        1000
    }

    fn writer<'a>(&'a mut self, _locator: &'a [Locator]) -> Self::Writer<'a> {
        MockWriter
    }

    async fn read(&mut self) -> &[u8] {
        let (_handle, data) = self.receive_channel.receive().await;
        self.receive_buffer = data;
        &self.receive_buffer
    }
}

impl Transport for MockTransport {
    type Participant = MockTransport;

    fn create_participant(&mut self, _domain_id: i32) -> Self::Participant {
        Self {
            receive_channel: self.receive_channel.clone(),
            receive_buffer: Vec::new(),
        }
    }

    fn delete_participant(&mut self, _handle: Guid) {}
}

#[test]
fn detect_stale_participant() {
    let receive_channel = Arc::new(Channel::new());
    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();

    let runtime = dust_dds::std_runtime::StdRuntime::default();

    let domain_participant_factory =
        DomainParticipantFactoryAsync::new(runtime, MockTransport::new(receive_channel.clone()));

    let participant = DomainParticipant::from(
        dust_dds::std_runtime::executor::block_on(domain_participant_factory.create_participant(
            domain_id,
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        ))
        .unwrap(),
    );

    let guid_prefix: [u8; 12] = <[u8; 16]>::from(participant.get_instance_handle())[0..12]
        .try_into()
        .unwrap();

    let reader_id = ENTITYID_UNKNOWN;
    const ENTITYID_SPDP_BUILTIN_PARTICIPANT_WRITER: EntityId =
        EntityId::new([0x00, 0x01, 0x00], BUILT_IN_WRITER_WITH_KEY);
    let writer_id = ENTITYID_SPDP_BUILTIN_PARTICIPANT_WRITER;
    let inline_qos_flag = false;
    let data_flag = true;
    let key_flag = false;
    let non_standard_payload_flag = false;
    let writer_sn = 1;
    let inline_qos = ParameterList::empty();
    let serialized_payload = Data::new(
        vec![
            0x00, 0x03, 0x00, 0x00, // PL_CDR_LE
            0x50, 0x00, 16, 0x00, // PID_PARTICIPANT_GUID, Length
            8, 8, 8, 8, // GuidPrefix
            8, 8, 8, 8, // GuidPrefix
            8, 8, 8, 8, // GuidPrefix
            0, 0, 1, 0xc1, // EntityId
            0x15, 0x00, 4, 0x00, // PID_PROTOCOL_VERSION, Length
            0x02, 0x04, 0x00, 0x00, // ProtocolVersion
            0x16, 0x00, 4, 0x00, // PID_VENDORID
            73, 74, 0x00, 0x00, // VendorId
            88, 0x00, 4, 0x00, // PID_BUILTIN_ENDPOINT_SET
            0x02, 0x00, 0x00, 0x00, //
            0x02, 0x00, 8, 0x00, // PID_PARTICIPANT_LEASE_DURATION
            2, 0x00, 0x00, 0x00, // Duration: seconds
            0, 0x00, 0x00, 0x00, // Duration: fraction
            0x01, 0x00, 0x00, 0x00, // PID_SENTINEL
        ]
        .into(),
    );
    let spdp_data_submessage = DataSubmessage::new(
        inline_qos_flag,
        data_flag,
        key_flag,
        non_standard_payload_flag,
        reader_id,
        writer_id,
        writer_sn,
        inline_qos,
        serialized_payload.as_ref(),
    );
    let mut buf = [0u8; 1024];
    let spdp_rtps_message =
        RtpsMessageWrite::from_submessages(&mut buf, &[&spdp_data_submessage], guid_prefix);

    dust_dds::std_runtime::executor::block_on(
        receive_channel.send(([0; 4], spdp_rtps_message.buffer().to_vec())),
    );

    std::thread::sleep(std::time::Duration::from_secs(1));

    assert_eq!(participant.get_discovered_participants().unwrap().len(), 1);

    // Wait longer than lease duration communicated in the discovery message
    std::thread::sleep(std::time::Duration::from_secs(2));

    assert_eq!(participant.get_discovered_participants().unwrap().len(), 0);
}

#[test]
fn xtypes_mismatch_does_not_abort_discovery() {
    let receive_channel = Arc::new(Channel::new());
    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();

    let runtime = dust_dds::std_runtime::StdRuntime::default();

    let domain_participant_factory =
        DomainParticipantFactoryAsync::new(runtime, MockTransport::new(receive_channel.clone()));

    let participant = DomainParticipant::from(
        dust_dds::std_runtime::executor::block_on(domain_participant_factory.create_participant(
            domain_id,
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        ))
        .unwrap(),
    );

    #[derive(dust_dds::infrastructure::type_support::DdsType)]
    struct LocalType1 {
        id: i32,
    }
    #[derive(dust_dds::infrastructure::type_support::DdsType)]
    struct LocalType2 {
        id: i32,
    }

    let topic1 = participant
        .create_topic::<LocalType1>(
            "Topic1",
            "LocalType1",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let topic2 = participant
        .create_topic::<LocalType2>(
            "Topic2",
            "LocalType2",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();

    let publisher = participant
        .create_publisher(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let _writer1 = publisher
        .create_datawriter::<LocalType1>(&topic1, QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let writer2 = publisher
        .create_datawriter::<LocalType2>(&topic2, QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();

    // 1. Announce remote participant via SPDP
    let remote_guid_prefix = [8; 12];
    const ENTITYID_SPDP_BUILTIN_PARTICIPANT_WRITER: EntityId =
        EntityId::new([0x00, 0x01, 0x00], BUILT_IN_WRITER_WITH_KEY);
    let spdp_payload = Data::new(
        vec![
            0x00, 0x03, 0x00, 0x00, // PL_CDR_LE
            0x50, 0x00, 16, 0x00, // PID_PARTICIPANT_GUID
            8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 0, 0, 1, 0xc1, 0x15, 0x00, 4,
            0x00, // PID_PROTOCOL_VERSION
            0x02, 0x04, 0x00, 0x00, 0x16, 0x00, 4, 0x00, // PID_VENDORID
            73, 74, 0x00, 0x00, 0x58, 0x00, 4, 0x00, // PID_BUILTIN_ENDPOINT_SET
            0x3f, 0x00, 0x00, 0x00, 0x02, 0x00, 8, 0x00, // PID_PARTICIPANT_LEASE_DURATION
            100, 0x00, 0x00, 0x00, 0, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00,
            0x00, // PID_SENTINEL
        ]
        .into(),
    );
    let spdp_submsg = DataSubmessage::new(
        false,
        true,
        false,
        false,
        ENTITYID_UNKNOWN,
        ENTITYID_SPDP_BUILTIN_PARTICIPANT_WRITER,
        1,
        ParameterList::empty(),
        spdp_payload.as_ref(),
    );
    let mut buf = [0u8; 1024];
    let spdp_msg =
        RtpsMessageWrite::from_submessages(&mut buf, &[&spdp_submsg], remote_guid_prefix);
    dust_dds::std_runtime::executor::block_on(
        receive_channel.send(([0; 4], spdp_msg.buffer().to_vec())),
    );

    std::thread::sleep(std::time::Duration::from_millis(100));

    // 2. Announce Reader 1 on Topic1 with mismatched TypeInformation (serialized_size > 0)
    const ENTITYID_SEDP_BUILTIN_SUBSCRIPTIONS_WRITER: EntityId =
        EntityId::new([0x00, 0x00, 0x04], BUILT_IN_WRITER_WITH_KEY);

    let reader1_sedp_payload = Data::new(
        vec![
            0x00, 0x03, 0x00, 0x00, // PL_CDR_LE
            0x5a, 0x00, 16, 0x00, // PID_ENDPOINT_GUID
            8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 0, 0, 1, 0x04, 0x50, 0x00, 16,
            0x00, // PID_PARTICIPANT_GUID
            8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 0, 0, 1, 0xc1, 0x05, 0x00, 12,
            0x00, // PID_TOPIC_NAME (Topic1)
            7, 0x00, 0x00, 0x00, b'T', b'o', b'p', b'i', b'c', b'1', 0, 0, 0x07, 0x00, 16,
            0x00, // PID_TYPE_NAME (LocalType1)
            11, 0x00, 0x00, 0x00, b'L', b'o', b'c', b'a', b'l', b'T', b'y', b'p', b'e', b'1', 0, 0,
            // PID_TYPE_INFORMATION: XCDR2 mutable struct TypeInformation with serialized_size > 0
            0x75, 0x00, 76, 0x00, 72, 0x00, 0x00, 0x00, // DHEADER (72 bytes)
            // minimal (id 0x1001, lc 4)
            0x01, 0x10, 0x00, 0x40, // emheader
            28, 0x00, 0x00, 0x00, // length
            100, 0x00, 0x00, 0x00, // typeobject_serialized_size = 100 > 0
            0xf1, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9,
            0, // type_id (EK_MINIMAL + 14-byte hash + pad)
            0, 0, 0, 0, // dependent_typeid_count
            0, 0, 0, 0, // dependent_typeids len
            // complete (id 0x1002, lc 4)
            0x02, 0x10, 0x00, 0x40, // emheader
            28, 0x00, 0x00, 0x00, // length
            100, 0x00, 0x00, 0x00, // typeobject_serialized_size = 100 > 0
            0xf2, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9,
            0, // type_id (EK_COMPLETE + 14-byte hash + pad)
            0, 0, 0, 0, // dependent_typeid_count
            0, 0, 0, 0, // dependent_typeids len
            0x01, 0x00, 0x00, 0x00, // PID_SENTINEL
        ]
        .into(),
    );
    let sedp_submsg1 = DataSubmessage::new(
        false,
        true,
        false,
        false,
        ENTITYID_UNKNOWN,
        ENTITYID_SEDP_BUILTIN_SUBSCRIPTIONS_WRITER,
        1,
        ParameterList::empty(),
        reader1_sedp_payload.as_ref(),
    );

    // 3. Announce Reader 2 on Topic2 (matching LocalType2)
    let reader2_sedp_payload = Data::new(
        vec![
            0x00, 0x03, 0x00, 0x00, // PL_CDR_LE
            0x5a, 0x00, 16, 0x00, // PID_ENDPOINT_GUID
            8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 0, 0, 2, 0x04, 0x50, 0x00, 16,
            0x00, // PID_PARTICIPANT_GUID
            8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 0, 0, 1, 0xc1, 0x05, 0x00, 12,
            0x00, // PID_TOPIC_NAME (Topic2)
            7, 0x00, 0x00, 0x00, b'T', b'o', b'p', b'i', b'c', b'2', 0, 0, 0x07, 0x00, 16,
            0x00, // PID_TYPE_NAME (LocalType2)
            11, 0x00, 0x00, 0x00, b'L', b'o', b'c', b'a', b'l', b'T', b'y', b'p', b'e', b'2', 0, 0,
            0x01, 0x00, 0x00, 0x00, // PID_SENTINEL
        ]
        .into(),
    );
    let sedp_submsg2 = DataSubmessage::new(
        false,
        true,
        false,
        false,
        ENTITYID_UNKNOWN,
        ENTITYID_SEDP_BUILTIN_SUBSCRIPTIONS_WRITER,
        2,
        ParameterList::empty(),
        reader2_sedp_payload.as_ref(),
    );

    let mut buf = [0u8; 2048];
    let sedp_msg = RtpsMessageWrite::from_submessages(
        &mut buf,
        &[&sedp_submsg1, &sedp_submsg2],
        remote_guid_prefix,
    );
    dust_dds::std_runtime::executor::block_on(
        receive_channel.send(([0; 4], sedp_msg.buffer().to_vec())),
    );

    std::thread::sleep(std::time::Duration::from_millis(500));

    // writer2 on Topic2 should have matched Reader 2, even though Reader 1 had a type mismatch
    assert_eq!(
        writer2.get_matched_subscriptions().unwrap().len(),
        1,
        "Writer 2 should have discovered Reader 2 despite Reader 1 type mismatch"
    );
}

#[test]
fn stale_participant_lease_expiry_unmatches_reader_and_unblocks_writer() {
    use dust_dds::{
        infrastructure::{
            qos::DataWriterQos,
            qos_policy::{
                DurabilityQosPolicy, DurabilityQosPolicyKind, HistoryQosPolicy,
                HistoryQosPolicyKind, ReliabilityQosPolicy, ReliabilityQosPolicyKind,
            },
            status::StatusKind,
            time::{Duration, DurationKind},
        },
        wait_set::{Condition, WaitSet},
    };

    let receive_channel = Arc::new(Channel::new());
    let domain_id = TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id();

    let domain_participant_factory = DomainParticipantFactoryAsync::new(
        dust_dds::std_runtime::StdRuntime::default(),
        MockTransport::new(receive_channel.clone()),
    );

    let participant = DomainParticipant::from(
        dust_dds::std_runtime::executor::block_on(domain_participant_factory.create_participant(
            domain_id,
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        ))
        .unwrap(),
    );

    #[derive(dust_dds::infrastructure::type_support::DdsType)]
    struct StaleType {
        id: i32,
    }

    let topic = participant
        .create_topic::<StaleType>(
            "StaleTopic",
            "StaleType",
            QosKind::Default,
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();
    let publisher = participant
        .create_publisher(QosKind::Default, NO_LISTENER, NO_STATUS)
        .unwrap();
    let writer_qos = DataWriterQos {
        reliability: ReliabilityQosPolicy {
            kind: ReliabilityQosPolicyKind::Reliable,
            max_blocking_time: DurationKind::Finite(Duration::new(5, 0)),
        },
        durability: DurabilityQosPolicy {
            kind: DurabilityQosPolicyKind::TransientLocal,
        },
        history: HistoryQosPolicy {
            kind: HistoryQosPolicyKind::KeepLast(1),
        },
        ..Default::default()
    };
    let writer = publisher
        .create_datawriter::<StaleType>(
            &topic,
            QosKind::Specific(writer_qos),
            NO_LISTENER,
            NO_STATUS,
        )
        .unwrap();

    let remote_guid_prefix = [9; 12];
    const ENTITYID_SPDP_BUILTIN_PARTICIPANT_WRITER: EntityId =
        EntityId::new([0x00, 0x01, 0x00], BUILT_IN_WRITER_WITH_KEY);
    const ENTITYID_SEDP_BUILTIN_SUBSCRIPTIONS_WRITER: EntityId =
        EntityId::new([0x00, 0x00, 0x04], BUILT_IN_WRITER_WITH_KEY);

    // Announce remote participant with a 2-second lease duration.
    let spdp_payload = Data::new(
        vec![
            0x00, 0x03, 0x00, 0x00, // PL_CDR_LE
            0x50, 0x00, 16, 0x00, // PID_PARTICIPANT_GUID
            9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 0, 0, 1, 0xc1, 0x15, 0x00, 4,
            0x00, // PID_PROTOCOL_VERSION
            0x02, 0x04, 0x00, 0x00, 0x16, 0x00, 4, 0x00, // PID_VENDORID
            73, 74, 0x00, 0x00, 0x58, 0x00, 4, 0x00, // PID_BUILTIN_ENDPOINT_SET
            0x3f, 0x00, 0x00, 0x00, 0x02, 0x00, 8,
            0x00, // PID_PARTICIPANT_LEASE_DURATION (2s)
            2, 0x00, 0x00, 0x00, 0, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, // PID_SENTINEL
        ]
        .into(),
    );
    let spdp_submsg = DataSubmessage::new(
        false,
        true,
        false,
        false,
        ENTITYID_UNKNOWN,
        ENTITYID_SPDP_BUILTIN_PARTICIPANT_WRITER,
        1,
        ParameterList::empty(),
        spdp_payload.as_ref(),
    );
    let mut buf = [0u8; 1024];
    let spdp_msg =
        RtpsMessageWrite::from_submessages(&mut buf, &[&spdp_submsg], remote_guid_prefix);
    dust_dds::std_runtime::executor::block_on(
        receive_channel.send(([0; 4], spdp_msg.buffer().to_vec())),
    );

    // Announce a Reliable reader on StaleTopic belonging to that remote participant.
    let sedp_payload = Data::new(
        vec![
            0x00, 0x03, 0x00, 0x00, // PL_CDR_LE
            0x5a, 0x00, 16, 0x00, // PID_ENDPOINT_GUID
            9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 0, 0, 1, 0x04, 0x50, 0x00, 16,
            0x00, // PID_PARTICIPANT_GUID
            9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 0, 0, 1, 0xc1, 0x05, 0x00, 16,
            0x00, // PID_TOPIC_NAME ("StaleTopic")
            11, 0x00, 0x00, 0x00, b'S', b't', b'a', b'l', b'e', b'T', b'o', b'p', b'i', b'c', 0, 0,
            0x07, 0x00, 16, 0x00, // PID_TYPE_NAME ("StaleType")
            10, 0x00, 0x00, 0x00, b'S', b't', b'a', b'l', b'e', b'T', b'y', b'p', b'e', 0, 0, 0,
            0x1a, 0x00, 12, 0x00, // PID_RELIABILITY (RELIABLE_RELIABILITY_QOS = 2)
            2, 0x00, 0x00, 0x00, 0, 0x00, 0x00, 0x00, 0, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00,
            0x00, // PID_SENTINEL
        ]
        .into(),
    );
    let sedp_submsg = DataSubmessage::new(
        false,
        true,
        false,
        false,
        ENTITYID_UNKNOWN,
        ENTITYID_SEDP_BUILTIN_SUBSCRIPTIONS_WRITER,
        1,
        ParameterList::empty(),
        sedp_payload.as_ref(),
    );
    let mut buf = [0u8; 1024];
    let sedp_msg =
        RtpsMessageWrite::from_submessages(&mut buf, &[&sedp_submsg], remote_guid_prefix);

    let cond = writer.get_statuscondition();
    cond.set_enabled_statuses(&[StatusKind::PublicationMatched])
        .unwrap();
    let mut ws = WaitSet::new();
    ws.attach_condition(Condition::StatusCondition(cond))
        .unwrap();

    dust_dds::std_runtime::executor::block_on(
        receive_channel.send(([0; 4], sedp_msg.buffer().to_vec())),
    );
    ws.wait(Duration::new(5, 0)).unwrap();
    assert_eq!(writer.get_matched_subscriptions().unwrap().len(), 1);

    // First sample fills KeepLast(1); the mock remote reader never ACKs it.
    writer.write(StaleType { id: 1 }, None).unwrap();

    // Second write blocks until the stale participant lease expires (2s < 5s max_blocking_time).
    writer.write(StaleType { id: 2 }, None).unwrap();
    assert!(writer.get_matched_subscriptions().unwrap().is_empty());
    writer
        .wait_for_acknowledgments(Duration::new(2, 0))
        .unwrap();

    // Injecting an unrelated packet must not re-match the expired participant's reader.
    let other_prefix = [7; 12];
    let other_spdp = Data::new(
        vec![
            0x00, 0x03, 0x00, 0x00, // PL_CDR_LE
            0x50, 0x00, 16, 0x00, // PID_PARTICIPANT_GUID
            7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 0, 0, 1, 0xc1, 0x15, 0x00, 4,
            0x00, // PID_PROTOCOL_VERSION
            0x02, 0x04, 0x00, 0x00, 0x16, 0x00, 4, 0x00, // PID_VENDORID
            73, 74, 0x00, 0x00, 0x58, 0x00, 4, 0x00, // PID_BUILTIN_ENDPOINT_SET
            0x02, 0x00, 0x00, 0x00, 0x02, 0x00, 8, 0x00, // PID_PARTICIPANT_LEASE_DURATION
            10, 0x00, 0x00, 0x00, 0, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, // PID_SENTINEL
        ]
        .into(),
    );
    let other_submsg = DataSubmessage::new(
        false,
        true,
        false,
        false,
        ENTITYID_UNKNOWN,
        ENTITYID_SPDP_BUILTIN_PARTICIPANT_WRITER,
        1,
        ParameterList::empty(),
        other_spdp.as_ref(),
    );
    let mut buf = [0u8; 1024];
    let other_msg = RtpsMessageWrite::from_submessages(&mut buf, &[&other_submsg], other_prefix);
    dust_dds::std_runtime::executor::block_on(
        receive_channel.send(([0; 4], other_msg.buffer().to_vec())),
    );
    std::thread::sleep(std::time::Duration::from_millis(200));

    assert!(
        writer.get_matched_subscriptions().unwrap().is_empty(),
        "Expired participant's reader must not be re-matched by later discovery cycles"
    );
}

struct CapturingWriter {
    sent: Arc<std::sync::Mutex<Vec<Vec<u8>>>>,
    buffer: Vec<u8>,
}

impl Write for CapturingWriter {
    fn write(&mut self, buf: &[u8]) {
        self.buffer.extend_from_slice(buf);
    }
    fn flush(&mut self) {
        self.sent
            .lock()
            .unwrap()
            .push(core::mem::take(&mut self.buffer));
    }
}

struct CapturingTransport {
    sent: Arc<std::sync::Mutex<Vec<Vec<u8>>>>,
    multicast: [Locator; 1],
}

impl RtpsParticipant for CapturingTransport {
    type Writer<'a> = CapturingWriter;
    fn guid(&self) -> Guid {
        Guid::new([3; 12], ENTITYID_PARTICIPANT)
    }
    fn default_unicast_locator_list(&self) -> &[Locator] {
        &[]
    }
    fn metatraffic_unicast_locator_list(&self) -> &[Locator] {
        &[]
    }
    fn metatraffic_multicast_locator_list(&self) -> &[Locator] {
        &self.multicast
    }
    fn default_multicast_locator_list(&self) -> &[Locator] {
        &[]
    }
    fn fragment_size(&self) -> usize {
        1000
    }
    fn writer<'a>(&'a mut self, _locator: &'a [Locator]) -> Self::Writer<'a> {
        CapturingWriter {
            sent: self.sent.clone(),
            buffer: Vec::new(),
        }
    }
    async fn read(&mut self) -> &[u8] {
        core::future::pending().await
    }
}

impl Transport for CapturingTransport {
    type Participant = CapturingTransport;
    fn create_participant(&mut self, _domain_id: i32) -> Self::Participant {
        Self {
            sent: self.sent.clone(),
            multicast: self.multicast,
        }
    }
    fn delete_participant(&mut self, _handle: Guid) {}
}

#[test]
fn participant_announces_the_configured_lease_duration() {
    let sent = Arc::new(std::sync::Mutex::new(Vec::new()));
    let transport = CapturingTransport {
        sent: sent.clone(),
        multicast: [Locator::new(
            1,
            7400,
            [239, 255, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        )],
    };
    let factory =
        DomainParticipantFactoryAsync::new(dust_dds::std_runtime::StdRuntime::default(), transport);
    let configuration = DustDdsConfigurationBuilder::new()
        .participant_lease_duration(core::time::Duration::from_secs(7))
        .build()
        .unwrap();
    let _participant = dust_dds::std_runtime::executor::block_on(
        factory
            .participant_builder(TEST_DOMAIN_ID_GENERATOR.generate_unique_domain_id())
            .configuration(configuration)
            .create(),
    )
    .unwrap();

    // PID_PARTICIPANT_LEASE_DURATION, length 8, 7 seconds, 0 fraction (little endian).
    let lease_parameter = [2, 0, 8, 0, 7, 0, 0, 0, 0, 0, 0, 0];
    let announced = |sent: &Vec<Vec<u8>>| {
        sent.iter().any(|m| {
            m.windows(lease_parameter.len())
                .any(|w| w == lease_parameter)
        })
    };
    let start = std::time::Instant::now();
    while !announced(&sent.lock().unwrap()) {
        assert!(
            start.elapsed() < std::time::Duration::from_secs(10),
            "no SPDP announcement with a 7 s lease"
        );
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}
