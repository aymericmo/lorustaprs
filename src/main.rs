use esp_idf_svc::eventloop::EspSystemEventLoop;
use esp_idf_svc::hal::delay::FreeRtos;
use esp_idf_svc::hal::gpio::PinDriver;
use esp_idf_svc::hal::peripherals::Peripherals;
use esp_idf_svc::hal::spi::{config::Config as SpiConfig, SpiDeviceDriver, SpiDriver, SpiDriverConfig};
use esp_idf_svc::hal::units::FromValueType;
use esp_idf_svc::nvs::EspDefaultNvsPartition;
use esp_idf_svc::wifi::{AuthMethod, BlockingWifi, ClientConfiguration, Configuration, EspWifi};
use log::{error, info, warn};
use std::io::Write;
use std::net::TcpStream;

// Récupération des variables au moment de la compilation
const WIFI_SSID: &str = env!("WIFI_SSID");
const WIFI_PASS: &str = env!("WIFI_PASS");
const APRS_CALLSIGN: &str = env!("APRS_CALLSIGN");
const APRS_PASSCODE: &str = env!("APRS_PASSCODE");
const APRS_SERVER: &str = env!("APRS_SERVER");

fn main() -> anyhow::Result<()> {
    // 1. Initialisation système et sortie série (115200 bauds par défaut)
    esp_idf_svc::sys::link_patches();
    esp_idf_svc::log::EspLogger::initialize_default();

    let freq_hz: i64 = env!("LORA_FREQ").parse()?;
    let sf: u8 = env!("LORA_SF").parse()?;
    info!("Démarrage iGate LoRa APRS ({}) - Fréq: {} Hz, SF{}", APRS_CALLSIGN, freq_hz, sf);

    let peripherals = Peripherals::take()?;
    let sys_loop = EspSystemEventLoop::take()?;
    let nvs = EspDefaultNvsPartition::take()?;

    // 2. Connexion Wi-Fi
    let mut wifi = BlockingWifi::wrap(
        EspWifi::new(peripherals.modem, sys_loop.clone(), Some(nvs))?,
        sys_loop,
    )?;
    wifi.set_configuration(&Configuration::Client(ClientConfiguration {
        ssid: WIFI_SSID.try_into().unwrap(),
        password: WIFI_PASS.try_into().unwrap(),
        auth_method: AuthMethod::WPA2Personal,
        ..Default::default()
    }))?;
    wifi.start()?;
    wifi.connect()?;
    wifi.wait_netif_up()?;
    info!("Wi-Fi connecté ! IP : {:?}", wifi.wifi().sta_netif().get_ip_info()?);

    // 3. Initialisation SPI et module SX1276
    let spi_driver = SpiDriver::new(
        peripherals.spi2, // VSPI sur ESP32
        peripherals.pins.gpio18, // SCK
        peripherals.pins.gpio23, // MOSI
        Some(peripherals.pins.gpio19), // MISO
        &SpiDriverConfig::new(),
    )?;
    let spi_device = SpiDeviceDriver::new(
        spi_driver,
        Some(peripherals.pins.gpio5), // CS
        &SpiConfig::new().baudrate(1.MHz().into()),
    )?;
    let reset_pin = PinDriver::output(peripherals.pins.gpio14)?;
    let mut delay = FreeRtos;

    let mut lora = sx127x_lora::LoRa::new(spi_device, reset_pin, freq_hz / 1_000_000, &mut delay)
        .map_err(|e| anyhow::anyhow!("Erreur init SX1276: {:?}", e))?;

    // Configuration radio stricte LoRa APRS Europe
    lora.set_frequency(freq_hz).unwrap(); // Fréquence exacte en Hz (433775000)
    lora.set_spreading_factor(sf).unwrap();
    lora.set_signal_bandwidth(125_000).unwrap();
    lora.set_coding_rate_4(5).unwrap();
    lora.set_crc(true).unwrap();
    lora.set_sync_word(0x12).unwrap();
    info!("Module SX1276 prêt en réception sur {} Hz", freq_hz);

    // 4. Connexion TCP vers APRS-IS
    let mut aprs_stream = TcpStream::connect(APRS_SERVER)?;
    let login_cmd = format!(
        "user {} pass {} vers Rust-iGate 0.1 filter r/48.8/2.3/50\r\n",
        APRS_CALLSIGN, APRS_PASSCODE
    );
    aprs_stream.write_all(login_cmd.as_bytes())?;
    info!("Connecté au serveur APRS-IS : {}", APRS_SERVER);

    // 5. Boucle principale RX -> APRS-IS
    loop {
        if let Ok(size) = lora.poll_irq(Some(100), &mut delay) {
            if let Ok(buffer) = lora.read_packet() {
                let payload = &buffer[..size];
                let rssi = lora.get_packet_rssi().unwrap_or(0);

                // Vérification de l'en-tête LoRa APRS (3 octets : '<', 0xFF, 0x01)
                if payload.starts_with(&[b'<', 0xFF, 0x01]) {
                    if let Ok(aprs_frame) = std::str::from_utf8(&payload[3..]) {
                        info!("RX [RSSI {} dBm] : {}", rssi, aprs_frame);
                        let line = format!("{}\r\n", aprs_frame);
                        if let Err(e) = aprs_stream.write_all(line.as_bytes()) {
                            error!("Erreur d'envoi APRS-IS : {}", e);
                        }
                    }
                } else {
                    warn!("Paquet LoRa ignoré (pas d'en-tête APRS) - {} octets", size);
                }
            }
        }
    }
}
