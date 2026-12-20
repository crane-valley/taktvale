use super::*;

pub fn encode_command(command: Command) -> io::Result<u8> {
    if !(-1..=1).contains(&command.x) || !(-1..=1).contains(&command.z) {
        return Err(invalid("Command outside direction range"));
    }
    let button = match command.button {
        Button::Wait => 0,
        Button::Light => 1,
        Button::Heavy => 2,
        Button::Dodge => 3,
        Button::Jump => 4,
    };
    Ok(9 * button + 3 * (command.z + 1) as u8 + (command.x + 1) as u8)
}

pub fn decode_command(value: u8) -> io::Result<Command> {
    let button = match value / 9 {
        0 => Button::Wait,
        1 => Button::Light,
        2 => Button::Heavy,
        3 => Button::Dodge,
        4 => Button::Jump,
        _ => return Err(invalid("Unknown command")),
    };
    Ok(Command {
        button,
        x: (value % 3) as i8 - 1,
        z: (value % 9 / 3) as i8 - 1,
    })
}

pub fn encode_turn(orders: Orders) -> io::Result<[u8; 4]> {
    let mut bits = 0;
    for (i, c) in orders.commands.into_iter().enumerate() {
        if !orders.online[i] && c != Command::default() {
            return Err(invalid("Inactive command"));
        }
        bits |= u32::from(encode_command(c)?) << (6 * i);
        bits |= u32::from(orders.online[i]) << (24 + i);
    }
    Ok(bits.to_le_bytes())
}

pub fn decode_turn(bytes: [u8; 4]) -> io::Result<Orders> {
    let bits = u32::from_le_bytes(bytes);
    if bits >> 28 != 0 {
        return Err(invalid("Reserved record bits"));
    }
    let mut o = Orders::default();
    for i in 0..PLAYERS {
        o.online[i] = bits & (1 << (24 + i)) != 0;
        o.commands[i] = decode_command(((bits >> (6 * i)) & 63) as u8)?;
        if !o.online[i] && o.commands[i] != Command::default() {
            return Err(invalid("Inactive command"));
        }
    }
    Ok(o)
}

pub fn encode_input(binding: u32, tick: u32, c: Command) -> io::Result<[u8; 9]> {
    let mut packet = [0; 9];
    packet[..4].copy_from_slice(&binding.to_le_bytes());
    packet[4..8].copy_from_slice(&tick.to_le_bytes());
    packet[8] = encode_command(c)?;
    Ok(packet)
}

pub fn decode_input(bytes: [u8; 9], binding: u32, tick: u32) -> io::Result<Command> {
    if bytes[..4] != binding.to_le_bytes() || bytes[4..8] != tick.to_le_bytes() {
        return Err(invalid("Stale binding or wrong turn"));
    }
    decode_command(bytes[8])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_commands_and_wire_boundaries() {
        for b in 0..=u8::MAX {
            if b > 44 {
                assert!(decode_command(b).is_err());
                continue;
            }
            let c = decode_command(b).unwrap();
            assert_eq!(encode_command(c).unwrap(), b);
            for slot in 0..4 {
                let mut v = Orders::default();
                v.commands[slot] = c;
                let record = encode_turn(v).unwrap();
                assert_eq!(decode_turn(record).unwrap(), v);
                let mut bad = record;
                bad[3] |= 128;
                assert!(decode_turn(bad).is_err());
                v.online[slot] = false;
                assert_eq!(encode_turn(v).is_ok(), c == Command::default());
                bad = record;
                bad[3] &= !(1 << slot);
                assert_eq!(decode_turn(bad).is_ok(), c == Command::default());
                let bad = u32::from_le_bytes(record) | (63 << (slot * 6));
                assert!(decode_turn(bad.to_le_bytes()).is_err());
            }
        }
        let c = Command {
            x: 1,
            z: -1,
            button: Button::Dodge,
        };
        let input = encode_input(18, 265, c).unwrap();
        assert_eq!(input, [18, 0, 0, 0, 9, 1, 0, 0, 29]);
        assert_eq!(decode_input(input, 18, 265).unwrap(), c);
        assert!(decode_input(input, 19, 265).is_err());
        assert!(decode_input(input, 18, 266).is_err());
        assert_eq!(encode_turn(Orders::default()).unwrap(), [4, 65, 16, 15]);
    }
}
