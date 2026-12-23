# Sits between the tunnel program and the app, for an address of the person's own.
# Cloudflare names the visitor's scheme in CF-Visitor. Who came over http is sent to
# https, everyone else goes on to the app. https.py <own port> <app port> <address>
import asyncio, json, sys

own, app, address = int(sys.argv[1]), int(sys.argv[2]), sys.argv[3]


async def copy(source, target):
    while data := await source.read(65536):
        target.write(data)
        await target.drain()


def answer(status, extra=""):
    text = f"HTTP/1.1 {status}\r\n{extra}Content-Length: 0\r\nConnection: close\r\n\r\n"
    return text.encode("latin-1")


def scheme(fields):
    for name, value in fields:
        if name == "cf-visitor":
            try:
                return json.loads(value).get("scheme")
            except (ValueError, AttributeError):
                return None


async def serve(reader, writer):
    onward = None
    try:
        head = await asyncio.wait_for(reader.readuntil(b"\r\n\r\n"), 60)
        first, *rest = head.decode("latin-1")[:-4].split("\r\n")
        fields = [(line.partition(":")[0].strip().lower(), line.partition(":")[2].strip()) for line in rest]
        if scheme(fields) == "http":
            method, target = (first.split(" ") + ["", ""])[:2]
            path = target if target.startswith("/") else "/"
            status = "301 Moved Permanently" if method in ("GET", "HEAD") else "308 Permanent Redirect"
            writer.write(answer(status, f"Location: https://{address}{path}\r\n"))
            await writer.drain()
            return
        # One request for each connection, so that every request is looked at. A
        # WebSocket keeps its own Connection line.
        if not any(name == "upgrade" for name, _ in fields):
            rest = [line for line, (name, _) in zip(rest, fields) if name != "connection"]
            rest.append("Connection: close")
        try:
            source, onward = await asyncio.open_connection("127.0.0.1", app)
        except OSError:
            writer.write(answer("502 Bad Gateway"))
            await writer.drain()
            return
        onward.write(("\r\n".join([first, *rest]) + "\r\n\r\n").encode("latin-1"))
        ways = [asyncio.create_task(copy(reader, onward)), asyncio.create_task(copy(source, writer))]
        _, open_ways = await asyncio.wait(ways, return_when=asyncio.FIRST_COMPLETED)
        for way in open_ways:
            way.cancel()
        await asyncio.gather(*ways, return_exceptions=True)
    except (OSError, asyncio.IncompleteReadError, asyncio.LimitOverrunError, asyncio.TimeoutError):
        pass
    finally:
        for end in (onward, writer):
            if end:
                end.close()


async def main():
    server = await asyncio.start_server(serve, "127.0.0.1", own, limit=1 << 18)
    async with server:
        await server.serve_forever()


asyncio.run(main())
