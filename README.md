# lorustaprs
Lora aprs ham radio for ESP32 boards

## Dependencies

### Fedora

```bash
sudo dnf install git wget flex bison gperf python3 python3-pip cmake ninja-build ccache dfu-util libusbx systemd-devel openssl-devel gcc gcc-c++
```

### Grant access serial

```bash
sudo usermod -a -G dialout $USER
```

### Cargo espup

```bash
cargo install espup espflash cargo-generate ldproxy
espup install
source ~/export-esp.sh
cargo build
. $HOME/export-esp.sh #You can add this to .bashrc
```
### Upload & run 

Upload & run 

```bash
cargo run --release
```

If you want see debug : 

```bash
espflash monitor
```
