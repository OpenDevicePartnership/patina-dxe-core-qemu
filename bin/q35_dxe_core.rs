//! DXE Core Sample X64 Binary for QEMU Q35
//!
//! ## License
//!
//! Copyright (c) Microsoft Corporation.
//!
//! SPDX-License-Identifier: Apache-2.0
//!
#![cfg(all(target_os = "uefi", feature = "x64"))]
#![no_std]
#![no_main]

use core::{ffi::c_void, panic::PanicInfo};
use patina::{debug::log::Format, performance::config::PerformanceConfig, peripheral::serial::uart::Uart16550};
use patina_adv_logger::{
    component::AdvancedLoggerComponent,
    logger::{AdvancedLogger, TargetFilter},
};
use patina_dxe_core::*;
use patina_ffs_extractors::CompositeSectionExtractor;
use patina_stacktrace::StackTrace;
use qemu_resources::{q35::component::service as q35_services, samples};
extern crate alloc;
use alloc::vec;
use qemu_exit::QEMUExit;

#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    log::error!("{}", info);

    if let Err(err) = unsafe { StackTrace::dump() } {
        log::error!("StackTrace: {}", err);
    }

    patina_debugger::breakpoint();

    qemu_fail()
}

/// patina-qemu sets the TSC frequency to 4 GHz for Q35.
const PATINA_QEMU_Q35_TSC_FREQUENCY: u64 = 4_000_000_000;

static LOGGER: AdvancedLogger<Uart16550> = AdvancedLogger::new(
    Format::Standard,
    &[
        TargetFilter { target: "goblin", log_level: log::LevelFilter::Off, hw_filter_override: None },
        TargetFilter { target: "gcd_measure", log_level: log::LevelFilter::Off, hw_filter_override: None },
        TargetFilter { target: "allocations", log_level: log::LevelFilter::Off, hw_filter_override: None },
        TargetFilter { target: "efi_memory_map", log_level: log::LevelFilter::Off, hw_filter_override: None },
        TargetFilter { target: "mm_comm", log_level: log::LevelFilter::Off, hw_filter_override: None },
        TargetFilter { target: "sw_mmi", log_level: log::LevelFilter::Off, hw_filter_override: None },
        TargetFilter { target: "patina_performance", log_level: log::LevelFilter::Off, hw_filter_override: None },
    ],
    log::LevelFilter::Info,
    // SAFETY: 0x402 is the QEMU Q35 debug-console I/O port owned by this logger.
    unsafe { Uart16550::new_io(0x402) },
);

#[cfg(feature = "enable_debugger")]
const _ENABLE_DEBUGGER: bool = true;
#[cfg(not(feature = "enable_debugger"))]
const _ENABLE_DEBUGGER: bool = false;

#[cfg(feature = "build_debugger")]
static DEBUGGER: patina_debugger::PatinaDebugger<Uart16550> =
    // SAFETY: 0x3F8 is the standard COM1 I/O port owned by the debugger.
    patina_debugger::PatinaDebugger::new(unsafe { Uart16550::new_io(0x3F8) })
            .with_force_enable(_ENABLE_DEBUGGER)
            .with_log_policy(patina_debugger::DebuggerLoggingPolicy::FullLogging);

struct Q35;

// Default `MemoryInfo` implementation is sufficient for Q35.
impl MemoryInfo for Q35 {}

// Q35 should use TSC frequency calibrated from ACPI PM Timer.
impl CpuInfo for Q35 {
    const ENABLE_MP_SERVICES: bool = true;
    fn perf_timer_frequency() -> Option<u64> {
        Some(PATINA_QEMU_Q35_TSC_FREQUENCY)
    }
}

impl ComponentInfo for Q35 {
    fn configs(mut add: Add<Config>) {
        add.config(patina_mm::config::MmCommunicationConfiguration {
            acpi_base: patina_mm::config::AcpiBase::Mmio(0x0), // Actual ACPI base address will be set during boot
            cmd_port: patina_mm::config::MmiPort::Smi(0xB2),
            data_port: patina_mm::config::MmiPort::Smi(0xB3),
            enable_comm_buffer_updates: false,
            updatable_buffer_id: None,
            comm_buffers: vec![],
        });
        samples::add_configs(&mut add);
    }

    fn components(mut add: Add<Component>) {
        add.component(AdvancedLoggerComponent::<Uart16550>::new(&LOGGER));
        samples::add_components(&mut add);
        add.component(patina_usb_hid::UsbHidComponent);
        add.component(patina_uefi_hid::UefiHidComponent);
        add.component(q35_services::mm_config_provider::MmConfigurationProvider);
        add.component(q35_services::mm_control::QemuQ35PlatformMmControl::new());
        add.component(patina_mm::component::sw_mmi_manager::SwMmiManager::new());
        add.component(patina_mm::component::communicator::MmCommunicator::new());
        add.component(q35_services::mm_test::QemuQ35MmTest::new());
        add.component(patina_performance::component::protocol::MeasurementProtocolPublisher::new());
        add.component(patina_performance::component::property::PropertyPublisher::new());
        add.component(patina_performance::component::fbpt::FbptPublisher::new());
        add.component(patina_performance::component::mm_records::MmRecordCollector::new());
        add.component(patina_smbios::component::provider::SmbiosProvider::new(3, 9));
        add.component(patina_smbios::component::protocol_publisher::SmbiosProtocolPublisher::new());
        add.component(q35_services::smbios_platform::Q35SmbiosPlatform::new());
        add.component(patina_test::component::TestRunner::default().with_callback(|test_name, err_msg| {
            log::error!("Test {} failed: {}", test_name, err_msg);
            #[cfg(feature = "exit_on_patina_test_failure")]
            qemu_fail();
        }));
    }
}

impl PlatformInfo for Q35 {
    const UEFI_SPEC_VERSION: patina::UefiSpecVersion = patina::UefiSpecVersion::V2_7;
    type CpuInfo = Self;
    type MemoryInfo = Self;
    type ComponentInfo = Self;
    type Extractor = CompositeSectionExtractor;

    const DEFAULT_PERFORMANCE_CONFIG: PerformanceConfig = PerformanceConfig::new()
        .with_measurement(patina::performance::Measurement::DriverBindingStart)
        .with_measurement(patina::performance::Measurement::DriverBindingStop)
        .with_measurement(patina::performance::Measurement::LoadImage)
        .with_measurement(patina::performance::Measurement::StartImage);
}

static CORE: Core<Q35> = Core::new(CompositeSectionExtractor::new());

#[cfg_attr(target_os = "uefi", unsafe(export_name = "efi_main"))]
/// # Safety
/// We must take on faith that the physical_hob_list pointer is valid.
pub unsafe extern "efiapi" fn _start(physical_hob_list: *const c_void) -> ! {
    log::set_logger(&LOGGER).map(|()| log::set_max_level(log::LevelFilter::Trace)).unwrap();
    // SAFETY: The physical_hob_list pointer is considered valid at this point as it's provided by the previous
    // FW stage.
    unsafe {
        LOGGER.init(physical_hob_list).unwrap();
    }

    #[cfg(feature = "build_debugger")]
    patina_debugger::set_debugger(&DEBUGGER);

    log::info!("DXE Core Platform Binary v{}", env!("CARGO_PKG_VERSION"));
    CORE.entry_point(physical_hob_list)
}

fn qemu_fail() -> ! {
    // SAFETY: `X86::new` is unsafe as of qemu-exit 4.0.0 because the caller must
    // ensure that the provided I/O base matches a QEMU `isa-debug-exit` device. The
    // QEMU command line used to launch this firmware (in patina-qemu) configures
    // `isa-debug-exit,iobase=0xf4,iosize=0x04`.
    unsafe { qemu_exit::X86::new(0xf4, 0x1) }.exit_failure()
}
