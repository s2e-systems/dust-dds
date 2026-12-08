use alloc::{boxed::Box, sync::Arc};

use super::domain_participant::DomainParticipantAsync;
use crate::{
    dcps::{
        channels::rpc::{RpcClient, rpc_channel},
        dcps_mail::{
            CreateParticipantMail, DomainParticipantFactoryMail, DomainParticipantMail,
            SecurityInitFn,
        },
        dcps_participant_factory::initialize_security_plugins,
        listeners::domain_participant_listener::DcpsDomainParticipantListener,
        status_mask::StatusMask,
    },
    dds_async::domain_participant_listener::DomainParticipantListener,
    infrastructure::{
        configuration::DustDdsConfiguration,
        domain::DomainId,
        error::DdsResult,
        qos::{DomainParticipantFactoryQos, DomainParticipantQos, QosKind},
        status::StatusKind,
    },
    runtime::{Clock, DdsRuntime, Spawner, TaskHandle},
    security::plugins::{
        access_control::AccessControl, authentication::Authentication,
        cryptographic::Cryptographic, types::DdsSecurityPlugins,
    },
    transport::interface::Transport,
};

#[doc(hidden)]
pub type DcpsSender = RpcClient<DomainParticipantMail>;

/// Async version of [`DomainParticipantFactory`](crate::domain::domain_participant_factory::DomainParticipantFactory).
/// Unlike the sync version, the [`DomainParticipantFactoryAsync`] is not a singleton and can be created by means of
/// a constructor by passing a DDS runtime. This allows the factory
/// to spin tasks on an existing runtime which can be shared with other things outside Dust DDS.
pub struct DomainParticipantFactoryAsync {
    dcps_sender: RpcClient<DomainParticipantFactoryMail>,
    worker_task: Box<dyn TaskHandle>,
    run_loop: Arc<core::sync::atomic::AtomicBool>,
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

        self.dcps_sender
            .call(DomainParticipantFactoryMail::DeleteParticipant { participant_handle })
            .await?
            .expect_ok()
    }

    /// Async version of [`lookup_participant`](crate::domain::domain_participant_factory::DomainParticipantFactory::lookup_participant).
    pub async fn lookup_participant(
        &self,
        domain_id: DomainId,
    ) -> DdsResult<Option<DomainParticipantAsync>> {
        let reply = self
            .dcps_sender
            .call(DomainParticipantFactoryMail::LookupParticipant { domain_id })
            .await?;
        Ok(reply
            .expect_option_created_participant()?
            .map(|(handle, participant_sender)| {
                DomainParticipantAsync::new(participant_sender, domain_id, handle)
            }))
    }

    /// Async version of [`set_default_participant_qos`](crate::domain::domain_participant_factory::DomainParticipantFactory::set_default_participant_qos).
    pub async fn set_default_participant_qos(
        &self,
        qos: QosKind<DomainParticipantQos>,
    ) -> DdsResult<()> {
        self.dcps_sender
            .call(DomainParticipantFactoryMail::SetDefaultParticipantQos { qos: Box::new(qos) })
            .await?
            .expect_ok()
    }

    /// Async version of [`get_default_participant_qos`](crate::domain::domain_participant_factory::DomainParticipantFactory::get_default_participant_qos).
    pub async fn get_default_participant_qos(&self) -> DdsResult<DomainParticipantQos> {
        self.dcps_sender
            .call(DomainParticipantFactoryMail::GetDefaultParticipantQos)
            .await?
            .expect_participant_qos()
    }

    /// Async version of [`set_qos`](crate::domain::domain_participant_factory::DomainParticipantFactory::set_qos).
    pub async fn set_qos(&self, qos: QosKind<DomainParticipantFactoryQos>) -> DdsResult<()> {
        self.dcps_sender
            .call(DomainParticipantFactoryMail::SetQos { qos: Box::new(qos) })
            .await?
            .expect_ok()
    }

    /// Async version of [`get_qos`](crate::domain::domain_participant_factory::DomainParticipantFactory::get_qos).
    pub async fn get_qos(&self) -> DdsResult<DomainParticipantFactoryQos> {
        self.dcps_sender
            .call(DomainParticipantFactoryMail::GetQos)
            .await?
            .expect_factory_qos()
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
    pub fn new<R: DdsRuntime, T: Transport>(runtime: R, mut transport: T) -> Self {
        let clock = runtime.clock();
        let timer = runtime.timer();
        let spawner = runtime.spawner();
        let (dcps_sender, rpc_receiver) = rpc_channel();
        let spawner_handle = spawner.clone();

        let mut domain_participant_factory =
            crate::dcps::dcps_participant_factory::DcpsParticipantFactory::new();
        let run_loop = Arc::new(core::sync::atomic::AtomicBool::new(true));
        let run_loop_clone = run_loop.clone();
        let clock_clone = clock.clone();
        let timer_clone = timer.clone();
        let spawner_clone = spawner.clone();
        let worker_task = spawner_handle.spawn(async move {
            let span = tracing::trace_span!("dds_factory_loop");
            let _enter = span.enter();
            while run_loop_clone.load(core::sync::atomic::Ordering::Relaxed) {
                let (user_mail, reply_sender) = rpc_receiver.receive().await;
                let now = clock_clone.now();
                let reply = domain_participant_factory
                    .handle_factory_mail(
                        user_mail,
                        now,
                        &timer_clone,
                        &clock_clone,
                        &spawner_clone,
                        &mut transport,
                    )
                    .await;
                reply_sender.send(reply);
            }
        });
        Self {
            dcps_sender,
            worker_task: Box::new(worker_task),
            run_loop,
        }
    }

    #[doc(hidden)]
    pub fn shutdown(&self) {
        self.run_loop
            .store(false, core::sync::atomic::Ordering::Relaxed);
        self.worker_task.join();
    }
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
        let security_init: Option<SecurityInitFn> = self.security.map(|mut s| {
            Box::new(move |domain_id, qos: &DomainParticipantQos, guid| {
                initialize_security_plugins(&mut s, domain_id, qos, guid)
            }) as SecurityInitFn
        });
        let reply = self
            .factory
            .dcps_sender
            .call(DomainParticipantFactoryMail::CreateParticipant(Box::new(
                CreateParticipantMail {
                    domain_id: self.domain_id,
                    qos: self.qos,
                    dcps_listener: self.dcps_listener,
                    listener_mask: self.listener_mask,
                    configuration: self.configuration,
                    security_init,
                },
            )))
            .await?;

        let (participant_handle, participant_sender) = reply.expect_created_participant()?;

        Ok(DomainParticipantAsync::new(
            participant_sender,
            self.domain_id,
            participant_handle,
        ))
    }
}
