#!/usr/bin/env python3
"""Минимальный MC 1.21.1 (protocol 767) бот для спайка 002.

Offline-mode: без шифрования. Сжатие zlib поддержано (login_compression).
Умеет: залогиниться (handshake → login → configuration → play), отвечать на
keepalive/ping, отправлять N unsigned chat-сообщений, выйти.
Этим покрываются PlayerLoggedInEvent/PlayerLoggedOutEvent и ServerChatEvent —
то, чего консольный `say` НЕ триггерит.

Использование: bot.py <host> <port> <name> <chats> <interval_ms> [stay_ms]
"""
import socket
import struct
import sys
import time
import zlib

PROTOCOL = 767


def varint(v: int) -> bytes:
    out = b""
    v &= 0xFFFFFFFF
    while True:
        b = v & 0x7F
        v >>= 7
        if v:
            out += bytes([b | 0x80])
        else:
            out += bytes([b])
            return out


def mc_string(s: str) -> bytes:
    b = s.encode("utf-8")
    return varint(len(b)) + b


class Conn:
    def __init__(self, host: str, port: int):
        self.sock = socket.create_connection((host, port), timeout=30)
        self.buf = b""
        self.compression = -1  # threshold; -1 = off
        self.wbits_off = False

    def _read_raw(self, n: int) -> bytes:
        while len(self.buf) < n:
            chunk = self.sock.recv(65536)
            if not chunk:
                raise ConnectionError("eof")
            self.buf += chunk
        out, self.buf = self.buf[:n], self.buf[n:]
        return out

    def _read_varint(self) -> int:
        num = 0
        for i in range(5):
            b = self._read_raw(1)[0]
            num |= (b & 0x7F) << (7 * i)
            if not (b & 0x80):
                return num
        raise ValueError("varint too long")

    def read_packet(self):
        """-> (packet_id, payload). Учитывает сжатие."""
        length = self._read_varint()
        data = self._read_raw(length)
        if self.compression >= 0:
            # после set_compression: [data_length varint][data]
                # data_length==0 → несжатый
            idx = 0
            shift = 0
            dlen = 0
            while True:
                b = data[idx]; idx += 1
                dlen |= (b & 0x7F) << shift
                shift += 7
                if not (b & 0x80):
                    break
            rest = data[idx:]
            if dlen != 0:
                rest = zlib.decompress(rest)
            data = rest
        # packet id
        idx = 0
        shift = 0
        pid = 0
        while True:
            b = data[idx]; idx += 1
            pid |= (b & 0x7F) << shift
            shift += 7
            if not (b & 0x80):
                break
        return pid, data[idx:]

    def send_packet(self, pid: int, payload: bytes):
        body = varint(pid) + payload
        if self.compression >= 0:
            if len(body) >= self.compression:
                comp = zlib.compress(body)
                packet = varint(len(body)) + comp
            else:
                packet = varint(0) + body
            self.sock.sendall(varint(len(packet)) + packet)
        else:
            self.sock.sendall(varint(len(body)) + body)


def run_bot(host, port, name, chats, interval_ms, stay_ms=0):
    c = Conn(host, port)
    # handshake
    c.send_packet(0x00, varint(PROTOCOL) + mc_string(host) + struct.pack(">H", port) + varint(2))
    # login start: name + uuid (offline uuid — фиксированный из имени для стабильности)
    import uuid as uuidlib
    u = uuidlib.uuid3(uuidlib.NAMESPACE_DNS, "OfflinePlayer:" + name)
    c.send_packet(0x00, mc_string(name) + u.bytes)

    state = "login"
    play_logged = False
    sent = 0
    deadline = time.monotonic() + 120
    chat_times = []
    joined_at = None

    while time.monotonic() < deadline:
        pid, data = c.read_packet()
        if state == "login":
            if pid == 0x03:  # login_compression
                thr = data[0] if data else 0
                c.compression = thr
            elif pid == 0x02:  # login_success
                c.send_packet(0x03, b"")  # login_acknowledged
                state = "configuration"
            elif pid == 0x00:
                raise ConnectionError("login disconnect: " + repr(data[:200]))
        elif state == "configuration":
            if pid == 0x03:  # finish_configuration
                c.send_packet(0x03, b"")  # ack
                state = "play"
            elif pid == 0x04:  # keepalive
                c.send_packet(0x04, data[:8])
            elif pid == 0x05:  # ping
                c.send_packet(0x05, data[:4])  # pong
            elif pid == 0x0E:  # select_known_packs → echo списка сервера
                c.send_packet(0x07, data)
            elif pid == 0x02:
                raise ConnectionError("config disconnect: " + repr(data[:200]))
        elif state == "play":
            if not play_logged:
                play_logged = True
                joined_at = time.monotonic()
            if pid == 0x26:  # keep_alive
                c.send_packet(0x18, data[:8])
            elif pid == 0x35:  # ping
                c.send_packet(0x27, data[:4])  # pong
            elif pid == 0x1D:
                raise ConnectionError("play disconnect: " + repr(data[:200]))
            if play_logged and sent < chats:
                # первая отправка — сразу после входа в play
                if not chat_times or (time.monotonic() - chat_times[-1]) * 1000 >= interval_ms:
                    msg = f"bot-msg-{sent}-{'y' * 32}"
                    ts_ms = int(time.time() * 1000)
                    payload = (
                        mc_string(msg)
                        + struct.pack(">q", ts_ms)
                        + struct.pack(">q", 0)        # salt
                        + b"\x00"                     # no signature
                        + varint(0)                   # lastSeen offset
                        + b"\x00\x00\x00"             # acknowledged bitset (20 bit)
                    )
                    c.send_packet(0x06, payload)
                    chat_times.append(time.monotonic())
                    sent += 1
            if sent >= chats:
                hold = stay_ms / 1000.0
                if joined_at and (time.monotonic() - chat_times[-1]) >= hold:
                    break
    c.sock.close()
    return {"name": name, "chats_sent": sent, "joined": play_logged}


if __name__ == "__main__":
    host = sys.argv[1]
    port = int(sys.argv[2])
    name = sys.argv[3]
    chats = int(sys.argv[4])
    interval = int(sys.argv[5])
    stay = int(sys.argv[6]) if len(sys.argv) > 6 else 1000
    print(run_bot(host, port, name, chats, interval, stay))
