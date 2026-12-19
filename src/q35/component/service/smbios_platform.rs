//! Q35 SMBIOS Platform Component
//!
//! Platform component that populates and publishes SMBIOS tables:
//! 1. Uses the type-safe `add_record<T>()` API for adding SMBIOS records
//! 2. Publishes the table after all records are added
//! 3. Uses structured record types (Type0, Type1)
//!
//! ## License
//!
//! Copyright (c) Microsoft Corporation.
//!
//! SPDX-License-Identifier: Apache-2.0
//!

extern crate alloc;
use alloc::{string::String, vec, vec::Vec};

use crate::smbios_blob::import_tables;

use patina::{
    component::{component, service::Service},
    error::Result,
};
use patina_smbios::{
    service::{SMBIOS_HANDLE_PI_RESERVED, Smbios, SmbiosExt, SmbiosTableHeader},
    smbios_record::{
        Type0PlatformFirmwareInformation, Type1SystemInformation, Type2BaseboardInformation, Type3SystemEnclosure,
    },
    smbios_types::{
        BiosCharacteristics, BiosCharacteristicsExt1, BiosCharacteristicsExt2, BoardType, BootUpState,
        ExtendedBiosRomSize, FeatureFlags, PowerSupplyState, SecurityStatus, ThermalState, WakeUpType,
    },
};

/// Q35 platform SMBIOS component that populates and publishes SMBIOS tables.
///
/// This component adds platform-specific SMBIOS records (Type 0 BIOS Information,
/// Type 1 System Information) and publishes the complete SMBIOS table to the
/// UEFI Configuration Table for OS consumption.
#[derive(Default)]
pub struct Q35SmbiosPlatform;

#[component]
impl Q35SmbiosPlatform {
    /// Creates a new Q35 SMBIOS platform component instance.
    pub fn new() -> Self {
        Self
    }

    fn entry_point(self, smbios: Service<dyn Smbios>) -> Result<()> {
        log::debug!("=== Q35 SMBIOS Platform Component ===");

        // Verify SMBIOS version
        let (major, minor) = smbios.version();
        log::trace!("SMBIOS Version: {}.{}", major, minor);

        // Type 0 describes this firmware, not QEMU's default BIOS, so it is produced here and the fw_cfg copy
        // is skipped. QEMU builds the remaining tables (including CPU and memory records) from its command line, so
        // those are preferred and the static records only get fallen back to when QEMU does not provide any.
        add_firmware_record(&smbios);
        let imported = fw_cfg_smbios_tables().map_or(0, |blob| import_tables(&*smbios, &blob));
        if imported > 0 {
            log::debug!("Imported {} SMBIOS records from fw_cfg", imported);
        } else {
            log::warn!("No SMBIOS records imported from fw_cfg, using static platform records");
            add_static_records(&smbios);
        }

        // QEMU's fw_cfg does not produce a Type 2 (Base Board) record, so it is always supplied statically,
        // (like Type 0). It references the Type 3 (System Enclosure) handle that is now on the table, whether
        // that came from fw_cfg or from the static fallback above.
        add_baseboard_record(&smbios);

        publish(&*smbios);
        log::debug!("SMBIOS platform component initialized successfully");
        Ok(())
    }
}

#[cfg(all(target_os = "uefi", target_arch = "x86_64", feature = "x64"))]
fn fw_cfg_smbios_tables() -> Option<Vec<u8>> {
    crate::q35::fw_cfg::read_file(crate::smbios_blob::SMBIOS_TABLES_FILE)
}

#[cfg(not(all(target_os = "uefi", target_arch = "x86_64", feature = "x64")))]
fn fw_cfg_smbios_tables() -> Option<Vec<u8>> {
    None
}

fn add_firmware_record(smbios: &Service<dyn Smbios>) {
    // Type 0: BIOS/Firmware Information
    let bios_info = Type0PlatformFirmwareInformation {
        header: SmbiosTableHeader::new(0, 0, SMBIOS_HANDLE_PI_RESERVED),
        vendor: 1,
        firmware_version: 2,
        bios_starting_address_segment: 0xE800,
        firmware_release_date: 3,
        firmware_rom_size: 0xFF, // 16MB
        characteristics: BiosCharacteristics::new().with_pci_supported(true),
        characteristics_ext1: BiosCharacteristicsExt1::new()
            .with_acpi_supported(true)
            .with_usb_legacy_supported(true)
            .with_smart_battery_supported(true),
        characteristics_ext2: BiosCharacteristicsExt2::new()
            .with_bios_boot_specification_supported(true)
            .with_uefi_spec_supported(true),
        system_bios_major_release: 1,
        system_bios_minor_release: 0,
        embedded_controller_major_release: 0xFF,
        embedded_controller_minor_release: 0xFF,
        extended_bios_rom_size: ExtendedBiosRomSize::new(),
        string_pool: vec![
            String::from("Patina Firmware"),
            String::from(env!("CARGO_PKG_VERSION")),
            String::from(option_env!("BUILD_DATE").unwrap_or("01/01/1970")),
        ],
    };

    match smbios.add_record(None, &bios_info) {
        Ok(handle) => log::trace!("  Type 0 (BIOS Info) - Handle 0x{:04X}", handle),
        Err(e) => log::warn!("  Failed to add Type 0: {:?}", e),
    }
}

fn add_static_records(smbios: &Service<dyn Smbios>) {
    log::trace!("Creating platform SMBIOS records...");

    // Type 1: System Information
    let system_info = Type1SystemInformation {
        header: SmbiosTableHeader::new(1, 0, SMBIOS_HANDLE_PI_RESERVED),
        manufacturer: 1,
        product_name: 2,
        version: 3,
        serial_number: 4,
        uuid: [0; 16],
        wake_up_type: WakeUpType::PowerSwitch,
        sku_number: 5,
        family: 6,
        string_pool: vec![
            String::from("QEMU"),
            String::from("Q35 Virtual Machine"),
            String::from("1.0"),
            String::from("VM-001"),
            String::from("Q35-STANDARD"),
            String::from("Virtual Machine Family"),
        ],
    };

    match smbios.add_record(None, &system_info) {
        Ok(handle) => log::trace!("  Type 1 (System Info) - Handle 0x{:04X}", handle),
        Err(e) => log::warn!("  Failed to add Type 1: {:?}", e),
    }

    let enclosure_info = Type3SystemEnclosure {
        header: SmbiosTableHeader::new(3, 0, SMBIOS_HANDLE_PI_RESERVED),
        manufacturer: 1,
        enclosure_type: 0x03, // Desktop
        version: 2,
        serial_number: 3,
        asset_tag_number: 4,
        bootup_state: BootUpState::Safe,
        power_supply_state: PowerSupplyState::Safe,
        thermal_state: ThermalState::Safe,
        security_status: SecurityStatus::Unknown,
        oem_defined: 0x00000000,
        height: 0x00,
        number_of_power_cords: 0x01,
        contained_element_count: 0x00,
        contained_element_record_length: 0x00,
        string_pool: vec![
            String::from("Example Corporation"),
            String::from("Example Chassis v1.0"),
            String::from("CHASSIS-99999"),
            String::from("ASSET-CHASSIS-001"),
        ],
    };

    match smbios.add_record(None, &enclosure_info) {
        Ok(handle) => log::trace!("  Type 3 (System Enclosure) - Handle 0x{:04X}", handle),
        Err(e) => log::warn!("  Failed to add Type 3: {:?}", e),
    }

    // Type 127 End-of-Table marker is automatically added by the manager during initialization
    log::trace!("Platform SMBIOS records created successfully");
}

/// Adds the Type 2 (Base Board Information) record. QEMU's fw_cfg does not produce one. This references
/// whichever Type 3 (System Enclosure) handle is on the table, whether from fw_cfg or the static fallback.
fn add_baseboard_record(smbios: &Service<dyn Smbios>) {
    let chassis_handle = smbios
        .next_record(SMBIOS_HANDLE_PI_RESERVED, Some(3))
        .ok()
        .flatten()
        .map(|(header, _)| header.handle)
        .unwrap_or(0xFFFF);

    let baseboard_info = Type2BaseboardInformation {
        header: SmbiosTableHeader::new(2, 0, SMBIOS_HANDLE_PI_RESERVED),
        manufacturer: 1,
        product: 2,
        version: 3,
        serial_number: 4,
        asset_tag: 5,
        feature_flags: FeatureFlags::new().with_hosting_board(true),
        location_in_chassis: 6,
        chassis_handle,
        board_type: BoardType::Motherboard,
        contained_object_handles: 0,
        string_pool: vec![
            String::from("Example Corporation"),
            String::from("Example Baseboard"),
            String::from("1.0"),
            String::from("MB-67890"),
            String::from("ASSET-MB-001"),
            String::from("Main Board Slot"),
        ],
    };

    match smbios.add_record(None, &baseboard_info) {
        Ok(handle) => log::trace!("  Type 2 (Base Board Info) - Handle 0x{:04X}", handle),
        Err(e) => log::warn!("  Failed to add Type 2: {:?}", e),
    }
}

fn publish(smbios: &dyn Smbios) {
    // Publish the SMBIOS table
    // This makes the table available to the OS via the UEFI Configuration Table
    log::debug!("Publishing SMBIOS table to Configuration Table...");
    match smbios.publish_table() {
        Ok((table_addr, entry_point_addr)) => {
            log::debug!("SMBIOS table published successfully");
            log::debug!("  Entry Point: 0x{:X}", entry_point_addr);
            log::debug!("  Table Data: 0x{:X}", table_addr);
            log::debug!("Use 'smbiosview' in UEFI Shell to view records");
        }
        Err(e) => {
            log::error!("Failed to publish SMBIOS table: {:?}", e);
            // Continue even if publication fails - this is not critical
        }
    }
}
