//! WCH CH559 SFR, xSFR, bit mask, and interrupt definitions.

// Core CPU & System SFRs
pub const P0: u8 = 0x80;
pub const SP: u8 = 0x81;
pub const DPL: u8 = 0x82;
pub const DPH: u8 = 0x83;
pub const ROM_ADDR_L: u8 = 0x84;
pub const ROM_ADDR_H: u8 = 0x85;
pub const ROM_CTRL: u8 = 0x86;
pub const ROM_STATUS: u8 = 0x86;
pub const PCON: u8 = 0x87;
pub const TCON: u8 = 0x88;
pub const TMOD: u8 = 0x89;
pub const TL0: u8 = 0x8A;
pub const TL1: u8 = 0x8B;
pub const TH0: u8 = 0x8C;
pub const TH1: u8 = 0x8D;
pub const ROM_DATA_L: u8 = 0x8E;
pub const ROM_DATA_H: u8 = 0x8F;

pub const P1: u8 = 0x90;
pub const SER1_IER: u8 = 0x91;
pub const SER1_DLM: u8 = 0x91;
pub const SER1_IIR: u8 = 0x92;
pub const SER1_FCR: u8 = 0x92;
pub const SER1_LCR: u8 = 0x93;
pub const SER1_MCR: u8 = 0x94;
pub const SER1_LSR: u8 = 0x95;
pub const SER1_MSR: u8 = 0x96;
pub const SER1_ADDR: u8 = 0x97;
pub const SER1_DIV: u8 = 0x97;
pub const SCON: u8 = 0x98;
pub const SBUF: u8 = 0x99;
pub const SER1_FIFO: u8 = 0x9A;
pub const SER1_DLL: u8 = 0x9A;
pub const PWM_DATA2: u8 = 0x9B;
pub const PWM_DATA: u8 = 0x9C;
pub const PWM_CTRL: u8 = 0x9D;
pub const PWM_CK_SE: u8 = 0x9E;
pub const PWM_CYCLE: u8 = 0x9F;

pub const P2: u8 = 0xA0;
pub const SAFE_MOD: u8 = 0xA1;
pub const CHIP_ID: u8 = 0xA1;
pub const XBUS_AUX: u8 = 0xA2;
pub const T3_SETUP: u8 = 0xA3;
pub const T3_COUNT_L: u8 = 0xA4;
pub const T3_CK_SE_L: u8 = 0xA4;
pub const T3_COUNT_H: u8 = 0xA5;
pub const T3_CK_SE_H: u8 = 0xA5;
pub const T3_END_L: u8 = 0xA6;
pub const T3_END_H: u8 = 0xA7;
pub const IE: u8 = 0xA8;
pub const T3_STAT: u8 = 0xA9;
pub const T3_CTRL: u8 = 0xAA;
pub const T3_DMA_CN: u8 = 0xAB;
pub const T3_DMA_AL: u8 = 0xAC;
pub const T3_DMA_AH: u8 = 0xAD;
pub const T3_FIFO_L: u8 = 0xAE;
pub const T3_FIFO_H: u8 = 0xAF;

pub const P3: u8 = 0xB0;
pub const GLOBAL_CFG: u8 = 0xB1;
pub const PLL_CFG: u8 = 0xB2;
pub const CLOCK_CFG: u8 = 0xB3;
pub const SPI1_STAT: u8 = 0xB4;
pub const SPI1_DATA: u8 = 0xB5;
pub const SPI1_CTRL: u8 = 0xB6;
pub const SPI1_CK_SE: u8 = 0xB7;
pub const IP: u8 = 0xB8;
pub const P1_IE: u8 = 0xB9;
pub const P1_DIR: u8 = 0xBA;
pub const P1_PU: u8 = 0xBB;
pub const P2_DIR: u8 = 0xBC;
pub const P2_PU: u8 = 0xBD;
pub const P3_DIR: u8 = 0xBE;
pub const P3_PU: u8 = 0xBF;

pub const P4_OUT: u8 = 0xC0;
pub const P4_IN: u8 = 0xC1;
pub const P4_DIR: u8 = 0xC2;
pub const P4_PU: u8 = 0xC3;
pub const P0_DIR: u8 = 0xC4;
pub const P0_PU: u8 = 0xC5;
pub const PORT_CFG: u8 = 0xC6;
pub const P5_IN: u8 = 0xC7;
pub const P4_CFG: u8 = 0xC7;
pub const T2CON: u8 = 0xC8;
pub const T2MOD: u8 = 0xC9;
pub const RCAP2L: u8 = 0xCA;
pub const RCAP2H: u8 = 0xCB;
pub const TL2: u8 = 0xCC;
pub const TH2: u8 = 0xCD;
pub const PIN_FUNC: u8 = 0xCE;
pub const GPIO_IE: u8 = 0xCF;

pub const PSW: u8 = 0xD0;
pub const USB_RX_LEN: u8 = 0xD1;
pub const UEP1_CTRL: u8 = 0xD2;
pub const UH_SETUP: u8 = 0xD2;
pub const UEP1_T_LEN: u8 = 0xD3;
pub const UEP2_CTRL: u8 = 0xD4;
pub const UH_RX_CTRL: u8 = 0xD4;
pub const UEP2_T_LEN: u8 = 0xD5;
pub const UH_EP_PID: u8 = 0xD5;
pub const UEP3_CTRL: u8 = 0xD6;
pub const UH_TX_CTRL: u8 = 0xD6;
pub const UEP3_T_LEN: u8 = 0xD7;
pub const UH_TX_LEN: u8 = 0xD7;
pub const USB_INT_FG: u8 = 0xD8;
pub const USB_INT_ST: u8 = 0xD9;
pub const USB_MIS_ST: u8 = 0xDA;
pub const USB_HUB_ST: u8 = 0xDB;
pub const UEP0_CTRL: u8 = 0xDC;
pub const UEP0_T_LEN: u8 = 0xDD;
pub const UEP4_CTRL: u8 = 0xDE;
pub const UEP4_T_LEN: u8 = 0xDF;

pub const ACC: u8 = 0xE0;
pub const USB_INT_EN: u8 = 0xE1;
pub const USB_CTRL: u8 = 0xE2;
pub const USB_DEV_AD: u8 = 0xE3;
pub const UDEV_CTRL: u8 = 0xE4;
pub const UHUB0_CTRL: u8 = 0xE4;
pub const UHUB1_CTRL: u8 = 0xE5;
pub const USB_DMA_AL: u8 = 0xE6;
pub const USB_DMA_AH: u8 = 0xE7;
pub const IE_EX: u8 = 0xE8;
pub const IP_EX: u8 = 0xE9;
pub const SLEEP_CTRL: u8 = 0xEA;
pub const WAKE_CTRL: u8 = 0xEB;
pub const ADC_DMA_AL: u8 = 0xEC;
pub const ADC_DMA_AH: u8 = 0xED;
pub const ADC_DMA_CN: u8 = 0xEE;
pub const ADC_CK_SE: u8 = 0xEF;

pub const B: u8 = 0xF0;
pub const ADC_STAT: u8 = 0xF1;
pub const ADC_CTRL: u8 = 0xF2;
pub const ADC_CHANN: u8 = 0xF3;
pub const ADC_FIFO_L: u8 = 0xF4;
pub const ADC_FIFO_H: u8 = 0xF5;
pub const ADC_SETUP: u8 = 0xF6;
pub const ADC_EX_SW: u8 = 0xF7;
pub const SPI0_STAT: u8 = 0xF8;
pub const SPI0_DATA: u8 = 0xF9;
pub const SPI0_CTRL: u8 = 0xFA;
pub const SPI0_CK_SE: u8 = 0xFB;
pub const SPI0_SETUP: u8 = 0xFC;
pub const XBUS_SPEED: u8 = 0xFD;
pub const RESET_KEEP: u8 = 0xFE;
pub const WDOG_COUNT: u8 = 0xFF;

// USB xSFR addresses (0x2446..=0x244F, mirrored at 0x2546..=0x254F)
pub const XSFR_UEP4_1_MOD: u16 = 0x2446;
pub const XSFR_UEP2_3_MOD: u16 = 0x2447;
pub const XSFR_UH_EP_MOD: u16 = 0x2447;
pub const XSFR_UEP0_DMA_H: u16 = 0x2448;
pub const XSFR_UEP0_DMA_L: u16 = 0x2449;
pub const XSFR_UEP1_DMA_H: u16 = 0x244A;
pub const XSFR_UEP1_DMA_L: u16 = 0x244B;
pub const XSFR_UEP2_DMA_H: u16 = 0x244C;
pub const XSFR_UEP2_DMA_L: u16 = 0x244D;
pub const XSFR_UEP3_DMA_H: u16 = 0x244E;
pub const XSFR_UEP3_DMA_L: u16 = 0x244F;

// Bit Masks
pub const CH559_CHIP_ID: u8 = 0x59;

// GLOBAL_CFG (0xB1)
pub const B_BOOT_LOAD: u8 = 0x20;
pub const B_SW_RESET: u8 = 0x10;
pub const B_CODE_WE: u8 = 0x08;
pub const B_DATA_WE: u8 = 0x04;
pub const B_XIR_XSFR: u8 = 0x02;
pub const B_WDOG_EN: u8 = 0x01;

// PCON (0x87)
pub const B_SMOD: u8 = 0x80;
pub const MASK_RST_FLAG: u8 = 0x30;
pub const RST_FLAG_SW: u8 = 0x00;
pub const RST_FLAG_POR: u8 = 0x10;
pub const RST_FLAG_WDOG: u8 = 0x20;
pub const RST_FLAG_PIN: u8 = 0x30;
pub const B_PD: u8 = 0x02;

// PLL_CFG (0xB2) & CLOCK_CFG (0xB3)
pub const MASK_PLL_MULT: u8 = 0x1F;
pub const MASK_USB_4X_DIV: u8 = 0xE0;
pub const B_OSC_EN_INT: u8 = 0x80;
pub const B_OSC_EN_XT: u8 = 0x40;
pub const B_WDOG_IF_TO: u8 = 0x20;
pub const MASK_SYS_CK_DIV: u8 = 0x1F;

// XBUS_AUX (0xA2)
pub const B_UART0_TX: u8 = 0x80;
pub const B_UART0_RX: u8 = 0x40;
pub const B_SAFE_MOD_ACT: u8 = 0x20;
pub const B_ALE_CLK_EN: u8 = 0x10;
pub const B_GF2: u8 = 0x08;
pub const B_DPTR_AUTO_INC: u8 = 0x04;
pub const B_DPS: u8 = 0x01;

// ROM_CTRL / ROM_STATUS (0x86)
pub const ROM_CMD_PROG: u8 = 0x9A;
pub const ROM_CMD_ERASE: u8 = 0xA6;
pub const B_ROM_ADDR_OK: u8 = 0x40;
pub const B_ROM_CMD_ERR: u8 = 0x02;
pub const B_ROM_CMD_TOUT: u8 = 0x01;

// IE (0xA8) & IP (0xB8)
pub const B_EA: u8 = 0x80;
pub const B_E_DIS: u8 = 0x40;
pub const B_ET2: u8 = 0x20;
pub const B_ES: u8 = 0x10;
pub const B_ET1: u8 = 0x08;
pub const B_EX1: u8 = 0x04;
pub const B_ET0: u8 = 0x02;
pub const B_EX0: u8 = 0x01;
pub const B_PH_FLAG: u8 = 0x80;
pub const B_PL_FLAG: u8 = 0x40;

// IE_EX (0xE8) & IP_EX (0xE9)
pub const B_IE_WDOG: u8 = 0x80;
pub const B_IE_GPIO: u8 = 0x40;
pub const B_IE_PWM1: u8 = 0x20;
pub const B_IE_UART1: u8 = 0x10;
pub const B_IE_ADC: u8 = 0x08;
pub const B_IE_USB: u8 = 0x04;
pub const B_IE_TMR3: u8 = 0x02;
pub const B_IE_SPI0: u8 = 0x01;
pub const B_IP_LEVEL: u8 = 0x80;

// GPIO_IE (0xCF)
pub const B_IE_IO_EDGE: u8 = 0x80;
pub const B_IE_RXD1_LO: u8 = 0x40;
pub const B_IE_P5_5_HI: u8 = 0x20;
pub const B_IE_P1_4_LO: u8 = 0x10;
pub const B_IE_P0_3_LO: u8 = 0x08;
pub const B_IE_P5_7_HI: u8 = 0x04;
pub const B_IE_P4_1_LO: u8 = 0x02;
pub const B_IE_RXD0_LO: u8 = 0x01;

// P5_IN / P4_CFG (0xC7)
pub const B_RST: u8 = 0x80;
pub const B_IO_INT_ACT: u8 = 0x40;
pub const B_HP: u8 = 0x20;
pub const B_HM: u8 = 0x10;
pub const B_SPI0_PIN_X: u8 = 0x08;
pub const B_P4_DRV: u8 = 0x04;
pub const B_DP: u8 = 0x02;
pub const B_DM: u8 = 0x01;

// PIN_FUNC (0xCE)
pub const B_PWM1_PIN_X: u8 = 0x80;
pub const B_TMR3_PIN_X: u8 = 0x40;
pub const B_T2EX_PIN_X: u8 = 0x20;
pub const B_UART0_PIN_X: u8 = 0x10;
pub const B_XBUS_EN: u8 = 0x08;
pub const B_XBUS_CS_OE: u8 = 0x04;
pub const B_XBUS_AH_OE: u8 = 0x02;
pub const B_XBUS_AL_OE: u8 = 0x01;

// Interrupt Numbers
pub const INT_NO_INT0: u8 = 0;
pub const INT_NO_TMR0: u8 = 1;
pub const INT_NO_INT1: u8 = 2;
pub const INT_NO_TMR1: u8 = 3;
pub const INT_NO_UART0: u8 = 4;
pub const INT_NO_TMR2: u8 = 5;
pub const INT_NO_SPI0: u8 = 6;
pub const INT_NO_TMR3: u8 = 7;
pub const INT_NO_USB: u8 = 8;
pub const INT_NO_ADC: u8 = 9;
pub const INT_NO_UART1: u8 = 10;
pub const INT_NO_PWM1: u8 = 11;
pub const INT_NO_GPIO: u8 = 12;
pub const INT_NO_WDOG: u8 = 13;

pub fn interrupt_vector(int_no: u8) -> u16 {
    0x0003 + (int_no as u16) * 8
}

pub fn sfr_name(addr: u8) -> Option<&'static str> {
    Some(match addr {
        P0 => "P0",
        SP => "SP",
        DPL => "DPL",
        DPH => "DPH",
        ROM_ADDR_L => "ROM_ADDR_L",
        ROM_ADDR_H => "ROM_ADDR_H",
        ROM_CTRL => "ROM_CTRL",
        PCON => "PCON",
        TCON => "TCON",
        TMOD => "TMOD",
        TL0 => "TL0",
        TL1 => "TL1",
        TH0 => "TH0",
        TH1 => "TH1",
        ROM_DATA_L => "ROM_DATA_L",
        ROM_DATA_H => "ROM_DATA_H",
        P1 => "P1",
        SER1_IER => "SER1_IER",
        SER1_IIR => "SER1_IIR",
        SER1_LCR => "SER1_LCR",
        SER1_MCR => "SER1_MCR",
        SER1_LSR => "SER1_LSR",
        SER1_MSR => "SER1_MSR",
        SER1_ADDR => "SER1_ADDR",
        SCON => "SCON",
        SBUF => "SBUF",
        SER1_FIFO => "SER1_FIFO",
        PWM_DATA2 => "PWM_DATA2",
        PWM_DATA => "PWM_DATA",
        PWM_CTRL => "PWM_CTRL",
        PWM_CK_SE => "PWM_CK_SE",
        PWM_CYCLE => "PWM_CYCLE",
        P2 => "P2",
        SAFE_MOD => "SAFE_MOD",
        XBUS_AUX => "XBUS_AUX",
        T3_SETUP => "T3_SETUP",
        T3_COUNT_L => "T3_COUNT_L",
        T3_COUNT_H => "T3_COUNT_H",
        T3_END_L => "T3_END_L",
        T3_END_H => "T3_END_H",
        IE => "IE",
        T3_STAT => "T3_STAT",
        T3_CTRL => "T3_CTRL",
        T3_DMA_CN => "T3_DMA_CN",
        T3_DMA_AL => "T3_DMA_AL",
        T3_DMA_AH => "T3_DMA_AH",
        T3_FIFO_L => "T3_FIFO_L",
        T3_FIFO_H => "T3_FIFO_H",
        P3 => "P3",
        GLOBAL_CFG => "GLOBAL_CFG",
        PLL_CFG => "PLL_CFG",
        CLOCK_CFG => "CLOCK_CFG",
        SPI1_STAT => "SPI1_STAT",
        SPI1_DATA => "SPI1_DATA",
        SPI1_CTRL => "SPI1_CTRL",
        SPI1_CK_SE => "SPI1_CK_SE",
        IP => "IP",
        P1_IE => "P1_IE",
        P1_DIR => "P1_DIR",
        P1_PU => "P1_PU",
        P2_DIR => "P2_DIR",
        P2_PU => "P2_PU",
        P3_DIR => "P3_DIR",
        P3_PU => "P3_PU",
        P4_OUT => "P4_OUT",
        P4_IN => "P4_IN",
        P4_DIR => "P4_DIR",
        P4_PU => "P4_PU",
        P0_DIR => "P0_DIR",
        P0_PU => "P0_PU",
        PORT_CFG => "PORT_CFG",
        P5_IN => "P5_IN",
        T2CON => "T2CON",
        T2MOD => "T2MOD",
        RCAP2L => "RCAP2L",
        RCAP2H => "RCAP2H",
        TL2 => "TL2",
        TH2 => "TH2",
        PIN_FUNC => "PIN_FUNC",
        GPIO_IE => "GPIO_IE",
        PSW => "PSW",
        USB_RX_LEN => "USB_RX_LEN",
        UEP1_CTRL => "UEP1_CTRL",
        UEP1_T_LEN => "UEP1_T_LEN",
        UEP2_CTRL => "UEP2_CTRL",
        UEP2_T_LEN => "UEP2_T_LEN",
        UEP3_CTRL => "UEP3_CTRL",
        UEP3_T_LEN => "UEP3_T_LEN",
        USB_INT_FG => "USB_INT_FG",
        USB_INT_ST => "USB_INT_ST",
        USB_MIS_ST => "USB_MIS_ST",
        USB_HUB_ST => "USB_HUB_ST",
        UEP0_CTRL => "UEP0_CTRL",
        UEP0_T_LEN => "UEP0_T_LEN",
        UEP4_CTRL => "UEP4_CTRL",
        UEP4_T_LEN => "UEP4_T_LEN",
        ACC => "ACC",
        USB_INT_EN => "USB_INT_EN",
        USB_CTRL => "USB_CTRL",
        USB_DEV_AD => "USB_DEV_AD",
        UDEV_CTRL => "UDEV_CTRL",
        UHUB1_CTRL => "UHUB1_CTRL",
        USB_DMA_AL => "USB_DMA_AL",
        USB_DMA_AH => "USB_DMA_AH",
        IE_EX => "IE_EX",
        IP_EX => "IP_EX",
        SLEEP_CTRL => "SLEEP_CTRL",
        WAKE_CTRL => "WAKE_CTRL",
        ADC_DMA_AL => "ADC_DMA_AL",
        ADC_DMA_AH => "ADC_DMA_AH",
        ADC_DMA_CN => "ADC_DMA_CN",
        ADC_CK_SE => "ADC_CK_SE",
        B => "B",
        ADC_STAT => "ADC_STAT",
        ADC_CTRL => "ADC_CTRL",
        ADC_CHANN => "ADC_CHANN",
        ADC_FIFO_L => "ADC_FIFO_L",
        ADC_FIFO_H => "ADC_FIFO_H",
        ADC_SETUP => "ADC_SETUP",
        ADC_EX_SW => "ADC_EX_SW",
        SPI0_STAT => "SPI0_STAT",
        SPI0_DATA => "SPI0_DATA",
        SPI0_CTRL => "SPI0_CTRL",
        SPI0_CK_SE => "SPI0_CK_SE",
        SPI0_SETUP => "SPI0_SETUP",
        XBUS_SPEED => "XBUS_SPEED",
        RESET_KEEP => "RESET_KEEP",
        WDOG_COUNT => "WDOG_COUNT",
        _ => return None,
    })
}
