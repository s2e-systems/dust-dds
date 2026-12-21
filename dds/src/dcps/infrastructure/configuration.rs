use crate::infrastructure::error::DdsResult;
use alloc::string::{String, ToString};
use core::time::Duration;

#[derive(Clone, PartialEq, Eq)]
/// This struct specifies the high-level configuration for a `DomainParticipant`. The configuration can be passed on participant creation via
/// [`DomainParticipantBuilderAsync::configuration`](crate::dds_async::domain_participant_factory::DomainParticipantBuilderAsync::configuration).
pub struct DustDdsConfiguration {
    domain_tag: String,
    participant_announcement_interval: Duration,
    participant_lease_duration: Duration,
    enable_type_information: bool,
}

impl core::fmt::Debug for DustDdsConfiguration {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("DustDdsConfiguration")
            .field("domain_tag", &self.domain_tag)
            .field(
                "participant_announcement_interval",
                &self.participant_announcement_interval,
            )
            .field(
                "participant_lease_duration",
                &self.participant_lease_duration,
            )
            .field("enable_type_information", &self.enable_type_information)
            .finish()
    }
}

impl DustDdsConfiguration {
    /// Domain tag to use for the participants
    pub fn domain_tag(&self) -> &str {
        self.domain_tag.as_ref()
    }

    /// Maximum interval at which the participant is announced on the network.
    pub fn participant_announcement_interval(&self) -> Duration {
        self.participant_announcement_interval
    }

    /// How long other participants consider this one alive without hearing from it.
    pub fn participant_lease_duration(&self) -> Duration {
        self.participant_lease_duration
    }

    /// Enable type information which allows exchanging details about the types of different topics
    pub fn enable_type_information(&self) -> bool {
        self.enable_type_information
    }
}

impl Default for DustDdsConfiguration {
    fn default() -> Self {
        Self {
            domain_tag: "".to_string(),
            participant_announcement_interval: Duration::from_secs(5),
            participant_lease_duration: Duration::from_secs(100),
            enable_type_information: true,
        }
    }
}

/// Builder for the [`DustDdsConfiguration`]
#[derive(Default)]
pub struct DustDdsConfigurationBuilder {
    configuration: DustDdsConfiguration,
}

impl DustDdsConfigurationBuilder {
    /// Construct a configuration builder with all the default options.
    pub fn new() -> Self {
        Self {
            configuration: Default::default(),
        }
    }

    /// Build a new configuration
    pub fn build(self) -> DdsResult<DustDdsConfiguration> {
        Ok(self.configuration)
    }

    /// Set the domain tag to use for the participants
    pub fn domain_tag(mut self, domain_tag: String) -> Self {
        self.configuration.domain_tag = domain_tag;
        self
    }

    /// Set the maximum interval at which the participant is announced on the network. This corresponds to the time
    /// between SPDP messages.
    pub fn participant_announcement_interval(
        mut self,
        participant_announcement_interval: Duration,
    ) -> Self {
        self.configuration.participant_announcement_interval = participant_announcement_interval;
        self
    }

    /// Set how long other participants consider this one alive without hearing from it,
    /// the leaseDuration announced in SPDP (RTPS 2.5 §8.5.3.2). Once it expires they
    /// remove this participant and its endpoints, so a reliable writer stops waiting
    /// for the acknowledgments of a reader whose process died. Keep it a few times the
    /// [`participant_announcement_interval`](Self::participant_announcement_interval).
    pub fn participant_lease_duration(mut self, participant_lease_duration: Duration) -> Self {
        self.configuration.participant_lease_duration = participant_lease_duration;
        self
    }

    /// Set whether type information should be enabled or disabled
    pub fn enable_type_information(mut self, enable_type_information: bool) -> Self {
        self.configuration.enable_type_information = enable_type_information;
        self
    }
}
