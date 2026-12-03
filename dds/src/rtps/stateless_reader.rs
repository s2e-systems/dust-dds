use crate::{
    rtps::cache_change::CacheChangeRead,
    rtps_messages::{submessages::data::DataSubmessage, types::Time},
    transport::types::{ENTITYID_UNKNOWN, EntityId, Guid, GuidPrefix},
};
use alloc::vec::Vec;

pub struct RtpsStatelessReader {
    guid: Guid,
    expected_writer_entity_id: Option<EntityId>,
    /// History cache of changes received by this reader.
    pub changes: Vec<CacheChangeRead>,
}

impl RtpsStatelessReader {
    pub const fn new(guid: Guid) -> Self {
        Self {
            guid,
            expected_writer_entity_id: None,
            changes: Vec::new(),
        }
    }

    pub const fn with_expected_writer_entity_id(mut self, entity_id: EntityId) -> Self {
        self.expected_writer_entity_id = Some(entity_id);
        self
    }

    pub const fn guid(&self) -> Guid {
        self.guid
    }

    #[tracing::instrument(skip(self))]
    pub fn on_data_submessage(
        &mut self,
        data_submessage: &DataSubmessage<'_>,
        source_guid_prefix: GuidPrefix,
        source_timestamp: Option<Time>,
    ) {
        let matches_reader = data_submessage.reader_id() == self.guid.entity_id()
            || (data_submessage.reader_id() == ENTITYID_UNKNOWN
                && self
                    .expected_writer_entity_id
                    .is_none_or(|expected| data_submessage.writer_id() == expected));
        if matches_reader {
            if let Ok(change) = CacheChangeRead::try_from_data_submessage(
                data_submessage,
                source_guid_prefix,
                source_timestamp,
            ) {
                tracing::trace!(guid=?self.guid, "Change pushed into history cache");
                self.changes.push(change);
            }
        }
    }
}
