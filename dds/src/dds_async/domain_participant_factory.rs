use alloc::boxed::Box;
use core::{future::Future, pin::Pin};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, mutex::Mutex};

use super::domain_participant::DomainParticipantAsync;
use crate::{
    dcps::{
        channels::rpc::RpcClient,
        dcps_mail::{DeleteParticipantMail, DomainParticipantMail},
        dcps_participant_factory::{DcpsParticipantFactory, SecurityPluginHandler},
        listeners::domain_participant_listener::DcpsDomainParticipantListener,
        status_mask::StatusMask,
    },
    dds_async::domain_participant_listener::DomainParticipantListener,
    infrastructure::{
        configuration::DustDdsConfiguration,
        domain::DomainId,
        error::DdsResult,
        instance::InstanceHandle,
        qos::{DomainParticipantFactoryQos, DomainParticipantQos, QosKind},
        status::StatusKind,
    },
    runtime::{Clock, DdsRuntime},
    security::plugins::{
        access_control::AccessControl, authentication::Authentication,
        cryptographic::Cryptographic, types::DdsSecurityPlugins,
    },
    transport::interface::Transport,
};

#[doc(hidden)]
pub type DcpsSender = RpcClient<DomainParticipantMail>;

type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

trait FactoryBackend: Send + Sync {
    fn create_participant(
        &self,
        domain_id: DomainId,
        qos: QosKind<DomainParticipantQos>,
        dcps_listener: Option<DcpsDomainParticipantListener>,
        listener_mask: StatusMask,
        configuration: DustDdsConfiguration,
        security: Option<Box<dyn SecurityPluginHandler>>,
    ) -> BoxFuture<'_, DdsResult<(InstanceHandle, DcpsSender)>>;

    fn delete_participant(
        &self,
        participant_handle: InstanceHandle,
    ) -> BoxFuture<'_, DdsResult<()>>;

    fn lookup_participant(
        &self,
        domain_id: DomainId,
    ) -> BoxFuture<'_, DdsResult<Option<(InstanceHandle, DcpsSender)>>>;

    fn set_default_participant_qos(
        &self,
        qos: QosKind<DomainParticipantQos>,
    ) -> BoxFuture<'_, DdsResult<()>>;

    fn get_default_participant_qos(&self) -> BoxFuture<'_, DdsResult<DomainParticipantQos>>;

    fn set_qos(&self, qos: QosKind<DomainParticipantFactoryQos>) -> BoxFuture<'_, DdsResult<()>>;

    fn get_qos(&self) -> BoxFuture<'_, DdsResult<DomainParticipantFactoryQos>>;
}

struct FactoryState<T: Transport> {
    dcps_factory: DcpsParticipantFactory,
    transport: T,
}

struct FactoryBackendImpl<R: DdsRuntime, T: Transport> {
    state: Mutex<CriticalSectionRawMutex, FactoryState<T>>,
    clock: R::ClockHandle,
    timer: R::TimerHandle,
    spawner: R::SpawnerHandle,
}

impl<R: DdsRuntime, T: Transport> FactoryBackend for FactoryBackendImpl<R, T> {
    fn create_participant(
        &self,
        domain_id: DomainId,
        qos: QosKind<DomainParticipantQos>,
        dcps_listener: Option<DcpsDomainParticipantListener>,
        listener_mask: StatusMask,
        configuration: DustDdsConfiguration,
        security: Option<Box<dyn SecurityPluginHandler>>,
    ) -> BoxFuture<'_, DdsResult<(InstanceHandle, DcpsSender)>> {
        Box::pin(async move {
            let mut state = self.state.lock().await;
            let FactoryState {
                dcps_factory,
                transport,
            } = &mut *state;
            dcps_factory.create_participant(
                domain_id,
                qos,
                dcps_listener,
                listener_mask,
                configuration,
                transport,
                self.clock.now(),
                &self.timer,
                &self.clock,
                &self.spawner,
                security,
            )
        })
    }

    fn delete_participant(
        &self,
        participant_handle: InstanceHandle,
    ) -> BoxFuture<'_, DdsResult<()>> {
        Box::pin(async move {
            let sender = {
                let state = self.state.lock().await;
                state
                    .dcps_factory
                    .get_participant_sender(&participant_handle)?
            };
            sender.execute(DeleteParticipantMail).await?;
            let mut state = self.state.lock().await;
            let FactoryState {
                dcps_factory,
                transport,
            } = &mut *state;
            dcps_factory.remove_participant(&participant_handle, transport)
        })
    }

    fn lookup_participant(
        &self,
        domain_id: DomainId,
    ) -> BoxFuture<'_, DdsResult<Option<(InstanceHandle, DcpsSender)>>> {
        Box::pin(async move {
            let state = self.state.lock().await;
            Ok(state.dcps_factory.lookup_participant(domain_id))
        })
    }

    fn set_default_participant_qos(
        &self,
        qos: QosKind<DomainParticipantQos>,
    ) -> BoxFuture<'_, DdsResult<()>> {
        Box::pin(async move {
            let mut state = self.state.lock().await;
            state.dcps_factory.set_default_participant_qos(qos)
        })
    }

    fn get_default_participant_qos(&self) -> BoxFuture<'_, DdsResult<DomainParticipantQos>> {
        Box::pin(async move {
            let mut state = self.state.lock().await;
            Ok(state.dcps_factory.get_default_participant_qos())
        })
    }

    fn set_qos(&self, qos: QosKind<DomainParticipantFactoryQos>) -> BoxFuture<'_, DdsResult<()>> {
        Box::pin(async move {
            let mut state = self.state.lock().await;
            state.dcps_factory.set_qos(qos)
        })
    }

    fn get_qos(&self) -> BoxFuture<'_, DdsResult<DomainParticipantFactoryQos>> {
        Box::pin(async move {
            let mut state = self.state.lock().await;
            Ok(state.dcps_factory.get_qos())
        })
    }
}

/// Async version of [`DomainParticipantFactory`](crate::domain::domain_participant_factory::DomainParticipantFactory).
/// Unlike the sync version, the [`DomainParticipantFactoryAsync`] is not a singleton and can be created by means of
/// a constructor by passing a DDS runtime. This allows the factory
/// to spin tasks on an existing runtime which can be shared with other things outside Dust DDS.
pub struct DomainParticipantFactoryAsync {
    backend: Box<dyn FactoryBackend>,
}

impl DomainParticipantFactoryAsync {
    /// Async version of [`create_participant`](crate::domain::domain_participant_factory::DomainParticipantFactory::create_participant).
    pub async fn create_participant(
        &self,
        domain_id: DomainId,
        qos: QosKind<DomainParticipantQos>,
        a_listener: Option<impl DomainParticipantListener + Send + 'static>,
        mask: &[StatusKind],
    ) -> DdsResult<DomainParticipantAsync> {
        let mut builder = self.participant_builder(domain_id).qos(qos);
        if let Some(listener) = a_listener {
            builder = builder.listener(listener, mask);
        }
        builder.create().await
    }

    /// Returns a [`DomainParticipantBuilderAsync`] to configure and create a new [`DomainParticipantAsync`]
    /// with custom [`DustDdsConfiguration`] and/or [`DdsSecurityPlugins`].
    pub fn participant_builder(
        &self,
        domain_id: DomainId,
    ) -> DomainParticipantBuilderAsync<'_, (), (), ()> {
        DomainParticipantBuilderAsync {
            factory: self,
            domain_id,
            qos: QosKind::Default,
            configuration: DustDdsConfiguration::default(),
            dcps_listener: None,
            listener_mask: StatusMask::default(),
            security: None,
        }
    }

    /// Async version of [`delete_participant`](crate::domain::domain_participant_factory::DomainParticipantFactory::delete_participant).
    pub async fn delete_participant(&self, participant: &DomainParticipantAsync) -> DdsResult<()> {
        let participant_handle = participant.get_instance_handle();
        self.backend.delete_participant(participant_handle).await
    }

    /// Async version of [`lookup_participant`](crate::domain::domain_participant_factory::DomainParticipantFactory::lookup_participant).
    pub async fn lookup_participant(
        &self,
        domain_id: DomainId,
    ) -> DdsResult<Option<DomainParticipantAsync>> {
        Ok(self
            .backend
            .lookup_participant(domain_id)
            .await?
            .map(|(handle, participant_sender)| {
                DomainParticipantAsync::new(participant_sender, domain_id, handle)
            }))
    }

    /// Async version of [`set_default_participant_qos`](crate::domain::domain_participant_factory::DomainParticipantFactory::set_default_participant_qos).
    pub async fn set_default_participant_qos(
        &self,
        qos: QosKind<DomainParticipantQos>,
    ) -> DdsResult<()> {
        self.backend.set_default_participant_qos(qos).await
    }

    /// Async version of [`get_default_participant_qos`](crate::domain::domain_participant_factory::DomainParticipantFactory::get_default_participant_qos).
    pub async fn get_default_participant_qos(&self) -> DdsResult<DomainParticipantQos> {
        self.backend.get_default_participant_qos().await
    }

    /// Async version of [`set_qos`](crate::domain::domain_participant_factory::DomainParticipantFactory::set_qos).
    pub async fn set_qos(&self, qos: QosKind<DomainParticipantFactoryQos>) -> DdsResult<()> {
        self.backend.set_qos(qos).await
    }

    /// Async version of [`get_qos`](crate::domain::domain_participant_factory::DomainParticipantFactory::get_qos).
    pub async fn get_qos(&self) -> DdsResult<DomainParticipantFactoryQos> {
        self.backend.get_qos().await
    }
}

#[cfg(feature = "std")]
static PARTICIPANT_FACTORY_ASYNC: std::sync::OnceLock<DomainParticipantFactoryAsync> =
    std::sync::OnceLock::new();

#[cfg(feature = "std")]
impl DomainParticipantFactoryAsync {
    /// This operation returns the [`DomainParticipantFactoryAsync`] singleton. The operation is idempotent, that is, it can be called multiple
    /// times without side-effects and it will return the same [`DomainParticipantFactoryAsync`] instance.
    #[tracing::instrument]
    pub fn get_instance() -> &'static Self {
        PARTICIPANT_FACTORY_ASYNC.get_or_init(|| {
            let runtime = crate::std_runtime::StdRuntime::default();
            let transport = crate::rtps_udp_transport::udp_transport::RtpsUdpTransport::default();
            Self::new(runtime, transport)
        })
    }

    /// This operation initializes and returns the [`DomainParticipantFactoryAsync`] singleton with a custom transport.
    /// Returns [`DdsError::PreconditionNotMet`](crate::infrastructure::error::DdsError::PreconditionNotMet) if the factory singleton has already been initialized.
    #[tracing::instrument(skip(transport))]
    pub fn get_custom_instance(
        transport: crate::rtps_udp_transport::udp_transport::RtpsUdpTransport,
    ) -> DdsResult<&'static Self> {
        if PARTICIPANT_FACTORY_ASYNC.get().is_some() {
            return Err(crate::infrastructure::error::DdsError::PreconditionNotMet(
                "DomainParticipantFactory has already been initialized".into(),
            ));
        }
        let runtime = crate::std_runtime::StdRuntime::default();
        PARTICIPANT_FACTORY_ASYNC
            .set(Self::new(runtime, transport))
            .map_err(|_| {
                crate::infrastructure::error::DdsError::PreconditionNotMet(
                    "DomainParticipantFactory has already been initialized".into(),
                )
            })?;
        Ok(PARTICIPANT_FACTORY_ASYNC
            .get()
            .expect("PARTICIPANT_FACTORY_ASYNC was just initialized"))
    }
}

impl DomainParticipantFactoryAsync {
    #[doc(hidden)]
    pub fn new<R: DdsRuntime, T: Transport>(runtime: R, transport: T) -> Self {
        let clock = runtime.clock();
        let timer = runtime.timer();
        let spawner = runtime.spawner();
        let backend = FactoryBackendImpl::<R, T> {
            state: Mutex::new(FactoryState {
                dcps_factory: DcpsParticipantFactory::new(),
                transport,
            }),
            clock,
            timer,
            spawner,
        };
        Self {
            backend: Box::new(backend),
        }
    }

    #[doc(hidden)]
    pub fn shutdown(&self) {}
}

/// Async builder for creating a [`DomainParticipantAsync`] with custom configuration and/or security plugins.
pub struct DomainParticipantBuilderAsync<'a, Auth = (), Access = (), Crypto = ()> {
    factory: &'a DomainParticipantFactoryAsync,
    domain_id: DomainId,
    qos: QosKind<DomainParticipantQos>,
    configuration: DustDdsConfiguration,
    dcps_listener: Option<DcpsDomainParticipantListener>,
    listener_mask: StatusMask,
    security: Option<DdsSecurityPlugins<Auth, Access, Crypto>>,
}

impl<'a, Auth, Access, Crypto> DomainParticipantBuilderAsync<'a, Auth, Access, Crypto>
where
    Auth: Authentication,
    Access: AccessControl,
    Crypto: Cryptographic,
{
    /// Set the [`DomainParticipantQos`] for the participant.
    pub fn qos(mut self, qos: QosKind<DomainParticipantQos>) -> Self {
        self.qos = qos;
        self
    }

    /// Set the [`DustDdsConfiguration`] for the participant.
    pub fn configuration(mut self, configuration: DustDdsConfiguration) -> Self {
        self.configuration = configuration;
        self
    }

    /// Set the [`DomainParticipantListener`] and status mask for the participant.
    pub fn listener(
        mut self,
        a_listener: impl DomainParticipantListener + Send + 'static,
        mask: &[StatusKind],
    ) -> Self {
        self.dcps_listener = Some(DcpsDomainParticipantListener::new(a_listener));
        self.listener_mask = mask.iter().collect();
        self
    }

    /// Set the [`DdsSecurityPlugins`] for the participant.
    pub fn security<NewAuth, NewAccess, NewCrypto>(
        self,
        security: DdsSecurityPlugins<NewAuth, NewAccess, NewCrypto>,
    ) -> DomainParticipantBuilderAsync<'a, NewAuth, NewAccess, NewCrypto>
    where
        NewAuth: Authentication,
        NewAccess: AccessControl,
        NewCrypto: Cryptographic,
    {
        DomainParticipantBuilderAsync {
            factory: self.factory,
            domain_id: self.domain_id,
            qos: self.qos,
            configuration: self.configuration,
            dcps_listener: self.dcps_listener,
            listener_mask: self.listener_mask,
            security: Some(security),
        }
    }

    /// Create the [`DomainParticipantAsync`] with the configured options.
    pub async fn create(self) -> DdsResult<DomainParticipantAsync> {
        let security: Option<Box<dyn SecurityPluginHandler>> = self
            .security
            .map(|s| Box::new(s) as Box<dyn SecurityPluginHandler>);
        let (participant_handle, participant_sender) = self
            .factory
            .backend
            .create_participant(
                self.domain_id,
                self.qos,
                self.dcps_listener,
                self.listener_mask,
                self.configuration,
                security,
            )
            .await?;

        Ok(DomainParticipantAsync::new(
            participant_sender,
            self.domain_id,
            participant_handle,
        ))
    }
}
