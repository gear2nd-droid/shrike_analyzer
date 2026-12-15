// FPGAの3バイトレジスタアクセス（起動時のバージョン確認用。計測中のAD/DAはSPIフレームで行う）。
// SPI Mode 0、MSB first。MOSI: [op][data_hi][data_lo] / MISO: [-][reply_hi][reply_lo]
use embedded_hal::digital::OutputPin;
use embedded_hal::spi::SpiBus;

pub const READ_VERSION: u8 = 0xF0;

// SPI/CSのエラーはまとめて()にする。
pub fn transact<SPI, CS>(spi: &mut SPI, cs: &mut CS, op: u8, data: u16) -> Result<u16, ()>
where
    SPI: SpiBus<u8>,
    CS: OutputPin,
{
    let mut frame = [op, (data >> 8) as u8, data as u8];
    cs.set_low().map_err(|_| ())?;
    // SPIが失敗してもCSは必ず戻す。flushでSCK完了を待ってからCSを上げる。
    let result = spi.transfer_in_place(&mut frame).and_then(|_| spi.flush());
    let cs_result = cs.set_high();
    result.map_err(|_| ())?;
    cs_result.map_err(|_| ())?;
    Ok(u16::from_be_bytes([frame[1], frame[2]]))
}
