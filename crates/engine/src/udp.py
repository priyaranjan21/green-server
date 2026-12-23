# Runs inside a server: passes UDP packets between Green Server and one local port.
# Frame on both pipes: client number, length (big-endian 16 bit each), then the packet.
import os, selectors, socket, struct, sys, time

port = int(sys.argv[1])
events = selectors.DefaultSelector()
events.register(0, selectors.EVENT_READ, None)
clients, seen, held = {}, {}, b""


def send(number, data):
    frame = memoryview(struct.pack(">HH", number, len(data)) + data)
    while frame:
        frame = frame[os.write(1, frame):]


def forget(number):
    events.unregister(clients[number])
    clients.pop(number).close()
    seen.pop(number)


while True:
    for key, _ in events.select(30):
        if key.data is None:
            chunk = os.read(0, 65536)
            if not chunk:
                sys.exit()
            held += chunk
            while len(held) >= 4:
                number, length = struct.unpack(">HH", held[:4])
                if len(held) < 4 + length:
                    break
                data, held = held[4:4 + length], held[4 + length:]
                if number not in clients:
                    link = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
                    link.connect(("127.0.0.1", port))
                    link.setblocking(False)
                    clients[number] = link
                    events.register(link, selectors.EVENT_READ, number)
                seen[number] = time.monotonic()
                try:
                    clients[number].send(data)
                except OSError:
                    pass  # Nothing listens yet. UDP senders expect loss.
        elif key.data in clients:
            try:
                data = clients[key.data].recv(65535)
            except OSError:
                continue
            seen[key.data] = time.monotonic()
            send(key.data, data)
    for number in [n for n, at in seen.items() if time.monotonic() - at > 300]:
        forget(number)
