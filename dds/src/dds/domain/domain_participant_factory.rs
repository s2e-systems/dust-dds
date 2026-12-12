use super::domain_participant::DomainParticipant;
use crate::{
    dds_async::domain_participant_factory::{
        DomainParticipantBuilderAsync, DomainParticipantFactoryAsync,
    },
    domain::domain_participant_listener::DomainParticipantListener,
    infrastructure::{
        configuration::DustDdsConfiguration,
        domain::DomainId,
        error::DdsResult,
        qos::{DomainParticipantFactoryQos, DomainParticipantQos, QosKind},
        status::StatusKind,
    },
    rtps_udp_transport::udp_transport::RtpsUdpTransport,
    runtime::DdsRuntime,
    security::plugins::{
        access_control::AccessControl, authentication::Authentication,
        cryptographic::Cryptographic, types::DdsSecurityPlugins,
    },
    std_runtime::{StdRuntime, executor::block_on},
    transport::interface::Transport,
};
use tracing::warn;

/// The sole purpose of this class is to allow the creation and destruction of [`DomainParticipant`] objects.
/// [`DomainParticipantFactory`] itself has no factory. It is a pre-existing singleton object that can be accessed by means of the
/// [`DomainParticipantFactory::get_instance`] operation.
pub struct DomainParticipantFactory<'a, R: DdsRuntime = StdRuntime, T: Transport = RtpsUdpTransport>
{
    participant_factory_async: &'a DomainParticipantFactoryAsync<R, T>,
}

impl<'a, R: DdsRuntime, T: Transport> DomainParticipantFactory<'a, R, T> {
    /// Construct a new [`DomainParticipantFactory`] from a [`DomainParticipantFactoryAsync`] reference.
    pub fn new(participant_factory_async: &'a DomainParticipantFactoryAsync<R, T>) -> Self {
        Self {
            participant_factory_async,
        }
    }

    /// This operation creates a new [`DomainParticipant`] object. The [`DomainParticipant`] signifies that the calling application intends
    /// to join the Domain identified by the `domain_id` argument.
    /// If the specified QoS policies are not consistent, the operation will fail and no [`DomainParticipant`] will be created.
    /// The value [`QosKind::Default`] can be used to indicate that the [`DomainParticipant`] should be created
    /// with the default DomainParticipant QoS set in the factory. The use of this value is equivalent to the application obtaining the
    /// default DomainParticipant QoS by means of the operation [`DomainParticipantFactory::get_default_participant_qos`] and using the resulting
    /// QoS to create the [`DomainParticipant`].
    #[tracing::instrument(skip(self, a_listener))]
    pub fn create_participant(
        &self,
        domain_id: DomainId,
        qos: QosKind<DomainParticipantQos>,
        a_listener: Option<impl DomainParticipantListener + Send + 'static>,
        mask: &[StatusKind],
    ) -> DdsResult<DomainParticipant> {
        block_on(
            self.participant_factory_async
                .create_participant(domain_id, qos, a_listener, mask),
        )
        .map(DomainParticipant::from)
    }

    /// Returns a [`DomainParticipantBuilder`] to configure and create a new [`DomainParticipant`]
    /// with custom [`DustDdsConfiguration`] and/or [`DdsSecurityPlugins`].
    pub fn participant_builder(
        &self,
        domain_id: DomainId,
    ) -> DomainParticipantBuilder<'_, R, T, (), (), ()> {
        DomainParticipantBuilder {
            builder_async: self
                .participant_factory_async
                .participant_builder(domain_id),
        }
    }

    /// This operation deletes an existing [`DomainParticipant`]. This operation can only be invoked if all domain entities belonging to
    /// the participant have already been deleted otherwise the error [`DdsError::PreconditionNotMet`](crate::infrastructure::error::DdsError::PreconditionNotMet) is returned. If the
    /// participant has been previously deleted this operation returns the error [`DdsError::AlreadyDeleted`](crate::infrastructure::error::DdsError::AlreadyDeleted).
    #[tracing::instrument(skip(self, participant))]
    pub fn delete_participant(&self, participant: &DomainParticipant) -> DdsResult<()> {
        block_on(
            self.participant_factory_async
                .delete_participant(&participant.clone().into()),
        )
    }

    /// This operation retrieves a previously created [`DomainParticipant`] belonging to the specified domain_id. If no such
    /// [`DomainParticipant`] exists, the operation will return a [`None`] value.
    /// If multiple [`DomainParticipant`] entities belonging to that domain_id exist, then the operation will return one of them. It is not
    /// specified which one.
    #[tracing::instrument(skip(self))]
    pub fn lookup_participant(&self, domain_id: DomainId) -> DdsResult<Option<DomainParticipant>> {
        Ok(
            block_on(self.participant_factory_async.lookup_participant(domain_id))?
                .map(DomainParticipant::from),
        )
    }

    /// This operation sets a default value of the [`DomainParticipantQos`] policies which will be used for newly created
    /// [`DomainParticipant`] entities in the case where the QoS policies are defaulted in the [`DomainParticipantFactory::create_participant`] operation.
    /// This operation will check that the resulting policies are self consistent; if they are not, the operation will have no effect and
    /// return a [`DdsError::InconsistentPolicy`](crate::infrastructure::error::DdsError::InconsistentPolicy).
    #[tracing::instrument(skip(self))]
    pub fn set_default_participant_qos(&self, qos: QosKind<DomainParticipantQos>) -> DdsResult<()> {
        block_on(
            self.participant_factory_async
                .set_default_participant_qos(qos),
        )
    }

    /// This operation retrieves the default value of the [`DomainParticipantQos`], that is, the QoS policies which will be used for
    /// newly created [`DomainParticipant`] entities in the case where the QoS policies are defaulted in the [`DomainParticipantFactory::create_participant`]
    /// operation.
    /// The values retrieved by [`DomainParticipantFactory::get_default_participant_qos`] will match the set of values specified on the last successful call to
    /// [`DomainParticipantFactory::set_default_participant_qos`], or else, if the call was never made, the default value of [`DomainParticipantQos`].
    #[tracing::instrument(skip(self))]
    pub fn get_default_participant_qos(&self) -> DdsResult<DomainParticipantQos> {
        block_on(self.participant_factory_async.get_default_participant_qos())
    }

    /// This operation sets the value of the [`DomainParticipantFactoryQos`] policies. These policies control the behavior of the object
    /// a factory for entities.
    /// Note that despite having QoS, the [`DomainParticipantFactory`] is not an Entity.
    /// This operation will check that the resulting policies are self consistent; if they are not, the operation will have no effect and
    /// return a [`DdsError::InconsistentPolicy`](crate::infrastructure::error::DdsError::InconsistentPolicy).
    #[tracing::instrument(skip(self))]
    pub fn set_qos(&self, qos: QosKind<DomainParticipantFactoryQos>) -> DdsResult<()> {
        block_on(self.participant_factory_async.set_qos(qos))
    }

    /// This operation returns the value of the [`DomainParticipantFactoryQos`] policies.
    #[tracing::instrument(skip(self))]
    pub fn get_qos(&self) -> DdsResult<DomainParticipantFactoryQos> {
        block_on(self.participant_factory_async.get_qos())
    }
}

impl<'a, R: DdsRuntime, T: Transport> DomainParticipantFactory<'a, R, T> {
    #[doc(hidden)]
    pub fn shutdown(&self) {
        self.participant_factory_async.shutdown();
    }
}

static PARTICIPANT_FACTORY: std::sync::OnceLock<DomainParticipantFactory<'static>> =
    std::sync::OnceLock::new();

impl DomainParticipantFactory<'static, StdRuntime, RtpsUdpTransport> {
    /// This operation returns the [`DomainParticipantFactory`] singleton. The operation is idempotent, that is, it can be called multiple
    /// times without side-effects and it will return the same [`DomainParticipantFactory`] instance.
    #[tracing::instrument]
    pub fn get_instance() -> &'static Self {
        PARTICIPANT_FACTORY.get_or_init(|| DomainParticipantFactory {
            participant_factory_async: DomainParticipantFactoryAsync::get_instance(),
        })
    }

    /// This operation initializes and returns the [`DomainParticipantFactory`] singleton with a custom transport.
    /// Returns [`DdsError::PreconditionNotMet`](crate::infrastructure::error::DdsError::PreconditionNotMet) if the factory singleton has already been initialized.
    #[tracing::instrument(skip(transport))]
    pub fn get_custom_instance(transport: RtpsUdpTransport) -> DdsResult<&'static Self> {
        let participant_factory_async =
            DomainParticipantFactoryAsync::get_custom_instance(transport)?;
        Ok(
            PARTICIPANT_FACTORY.get_or_init(|| DomainParticipantFactory {
                participant_factory_async,
            }),
        )
    }
}

/// Builder for creating a [`DomainParticipant`] with custom configuration and/or security plugins.
pub struct DomainParticipantBuilder<
    'a,
    R: DdsRuntime = StdRuntime,
    T: Transport = RtpsUdpTransport,
    Auth = (),
    Access = (),
    Crypto = (),
> {
    builder_async: DomainParticipantBuilderAsync<'a, R, T, Auth, Access, Crypto>,
}

impl<'a, R, T, Auth, Access, Crypto> DomainParticipantBuilder<'a, R, T, Auth, Access, Crypto>
where
    R: DdsRuntime,
    T: Transport,
    Auth: Authentication,
    Access: AccessControl,
    Crypto: Cryptographic,
{
    /// Set the [`DomainParticipantQos`] for the participant.
    pub fn qos(mut self, qos: QosKind<DomainParticipantQos>) -> Self {
        self.builder_async = self.builder_async.qos(qos);
        self
    }

    /// Set the [`DustDdsConfiguration`] for the participant.
    pub fn configuration(mut self, configuration: DustDdsConfiguration) -> Self {
        self.builder_async = self.builder_async.configuration(configuration);
        self
    }

    /// Set the [`DomainParticipantListener`] and status mask for the participant.
    pub fn listener(
        mut self,
        a_listener: impl DomainParticipantListener + Send + 'static,
        mask: &[StatusKind],
    ) -> Self {
        self.builder_async = self.builder_async.listener(a_listener, mask);
        self
    }

    /// Set the [`DdsSecurityPlugins`] for the participant.
    pub fn security<NewAuth, NewAccess, NewCrypto>(
        self,
        security: DdsSecurityPlugins<NewAuth, NewAccess, NewCrypto>,
    ) -> DomainParticipantBuilder<'a, R, T, NewAuth, NewAccess, NewCrypto>
    where
        NewAuth: Authentication,
        NewAccess: AccessControl,
        NewCrypto: Cryptographic,
    {
        DomainParticipantBuilder {
            builder_async: self.builder_async.security(security),
        }
    }

    /// Create the [`DomainParticipant`] with the configured options.
    pub fn create(self) -> DdsResult<DomainParticipant> {
        block_on(self.builder_async.create()).map(DomainParticipant::from)
    }
}
