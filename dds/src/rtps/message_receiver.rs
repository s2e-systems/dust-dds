use crate::{
    rtps_messages::{
        self,
        overall_structure::{RtpsMessageRead, RtpsSubmessageReadKind, Submessages},
        types::TIME_INVALID,
    },
    transport::types::{GUIDPREFIX_UNKNOWN, GuidPrefix, Locator, ProtocolVersion, VendorId},
};

use alloc::vec::Vec;

pub struct MessageReceiver<'a> {
    source_version: ProtocolVersion,
    source_vendor_id: VendorId,
    source_guid_prefix: GuidPrefix,
    dest_guid_prefix: GuidPrefix,
    _unicast_reply_locator_list: Vec<Locator>,
    _multicast_reply_locator_list: Vec<Locator>,
    have_timestamp: bool,
    timestamp: rtps_messages::types::Time,
    submessage_iter: Submessages<'a>,
}

impl<'a> Iterator for MessageReceiver<'a> {
    type Item = RtpsSubmessageReadKind<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        self.next_with_raw().map(|(submessage, _)| submessage)
    }
}

impl<'a> MessageReceiver<'a> {
    pub fn new(message: &RtpsMessageRead<'a>) -> Self {
        let header = message.header();
        Self {
            source_version: header.version(),
            source_vendor_id: header.vendor_id(),
            source_guid_prefix: header.guid_prefix(),
            dest_guid_prefix: GUIDPREFIX_UNKNOWN,
            _unicast_reply_locator_list: Vec::new(),
            _multicast_reply_locator_list: Vec::new(),
            have_timestamp: false,
            timestamp: TIME_INVALID,
            submessage_iter: message.submessages(),
        }
    }

    pub fn remaining_bytes(&self) -> &'a [u8] {
        self.submessage_iter.remaining_bytes()
    }

    pub fn skip_bytes(&mut self, count: usize) {
        self.submessage_iter.skip_bytes(count);
    }

    pub fn next_with_raw(&mut self) -> Option<(RtpsSubmessageReadKind<'a>, &'a [u8])> {
        while let Some((submessage, raw)) = self.submessage_iter.next_with_raw() {
            match submessage {
                RtpsSubmessageReadKind::AckNack(_)
                | RtpsSubmessageReadKind::Data(_)
                | RtpsSubmessageReadKind::DataFrag(_)
                | RtpsSubmessageReadKind::Gap(_)
                | RtpsSubmessageReadKind::Heartbeat(_)
                | RtpsSubmessageReadKind::HeartbeatFrag(_)
                | RtpsSubmessageReadKind::NackFrag(_)
                | RtpsSubmessageReadKind::SecureBody(_)
                | RtpsSubmessageReadKind::SecurePostfix(_)
                | RtpsSubmessageReadKind::SecurePrefix(_)
                | RtpsSubmessageReadKind::SecureRTPSPostfix(_)
                | RtpsSubmessageReadKind::SecureRTPSPrefix(_) => return Some((submessage, raw)),

                RtpsSubmessageReadKind::InfoDestination(m) => {
                    self.dest_guid_prefix = m.guid_prefix();
                }
                RtpsSubmessageReadKind::InfoReply(_) => todo!(),
                RtpsSubmessageReadKind::InfoSource(m) => {
                    self.source_vendor_id = m.vendor_id();
                    self.source_version = m.protocol_version();
                    self.source_guid_prefix = m.guid_prefix();
                }
                RtpsSubmessageReadKind::InfoTimestamp(m) => {
                    if !m.invalidate_flag() {
                        self.have_timestamp = true;
                        self.timestamp = m.timestamp();
                    } else {
                        self.have_timestamp = false;
                        self.timestamp = TIME_INVALID;
                    }
                }
                RtpsSubmessageReadKind::Pad(_) => (),
                RtpsSubmessageReadKind::HeaderExtension(_) => (),
            }
        }
        None
    }

    pub fn source_guid_prefix(&self) -> GuidPrefix {
        self.source_guid_prefix
    }

    pub fn source_timestamp(&self) -> Option<rtps_messages::types::Time> {
        if self.have_timestamp {
            Some(self.timestamp)
        } else {
            None
        }
    }
}
