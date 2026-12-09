package org.apache.coyote;

import java.io.ByteArrayOutputStream;
import java.io.DataOutputStream;
import java.io.IOException;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.util.concurrent.atomic.AtomicBoolean;

import jakarta.servlet.ServletConnection;
import org.apache.tomcat.util.buf.MessageBytes;
import org.apache.tomcat.util.http.parser.Host;
import org.apache.tomcat.util.net.ApplicationBufferHandler;

/** The package bridge to Coyote's package-private Request/Response action hooks. */
public final class UltrafastExchange implements ActionHook, InputBuffer, OutputBuffer {
    private static final int RESPONSE_LIMIT = 16 * 1024 * 1024;
    private final Request request = new Request();
    private final Response response = new Response();
    private final ByteArrayOutputStream output = new ByteArrayOutputStream();
    private ByteBuffer body;
    private boolean aborted;

    public UltrafastExchange(ByteBuffer frame) {
        request.setMethod(text(frame));
        set(request.requestURI(), field(frame));
        if (frame.getInt(frame.position()) == -1) {
            frame.getInt();
        } else {
            set(request.queryString(), field(frame));
        }
        String authority = text(frame);
        boolean http11 = frame.getInt() == 1;
        request.protocol().setString(http11 ? "HTTP/1.1" : "HTTP/1.0");
        request.scheme().setString("http");
        String remote = text(frame);
        request.remoteAddr().setString(remote);
        request.remoteHost().setString(remote);
        request.peerAddr().setString(remote);
        request.setRemotePort(frame.getInt());
        String local = text(frame);
        request.localAddr().setString(local);
        request.localName().setString(local);
        request.setLocalPort(frame.getInt());
        int headers = frame.getInt();
        var mime = request.getMimeHeaders();
        for (int i = 0; i < headers; i++) {
            set(mime.addValue(text(frame)), field(frame));
        }
        if (!authority.isEmpty()) {
            // HTTP absolute-form uses the authority in the target, not the Host field.
            mime.setValue("host").setString(authority);
        }
        try {
            var host = mime.getUniqueValue("host");
            if (host == null) {
                if (http11) {
                    aborted = true;
                }
                request.serverName().setString(local);
                request.setServerPort(request.getLocalPort());
            } else {
                String value = host.toString();
                int colon = Host.parse(host);
                request.serverName().setString(colon < 0 ? value : value.substring(0, colon));
                int port = colon < 0 ? -1 : Integer.parseInt(value.substring(colon + 1));
                if (value.isEmpty() || port > 65535 || port == 0) {
                    aborted = true;
                }
                request.setServerPort(port);
            }
        } catch (IllegalArgumentException malformedHost) {
            aborted = true;
        }
        byte[] payload = new byte[frame.remaining()];
        frame.get(payload);
        body = ByteBuffer.wrap(payload);
        request.setInputBuffer(this);
        request.setResponse(response);
        request.setHook(this);
        request.markStartTime();
        response.setRequest(request);
        response.setOutputBuffer(this);
        response.setHook(this);
    }

    public byte[] dispatch(Adapter adapter, String server) throws Exception {
        if (aborted) {
            response.setStatus(400);
        } else {
            adapter.service(request, response);
            if (aborted) {
                throw new IOException("Servlet aborted the response");
            }
        }
        var headers = response.getMimeHeaders();
        if (response.getContentType() != null) {
            headers.setValue("content-type").setString(response.getContentType());
        }
        if (response.getContentLanguage() != null) {
            headers.setValue("content-language").setString(response.getContentLanguage());
        }
        if (response.getContentLengthLong() >= 0) {
            headers.setValue("content-length").setLong(response.getContentLengthLong());
        }
        if (server != null && !server.isBlank()) {
            headers.setValue("server").setString(server);
        }
        var metadata = new ByteArrayOutputStream();
        try (var wire = new DataOutputStream(metadata)) {
            wire.writeInt(response.getStatus());
            wire.writeInt(headers.size());
            for (int i = 0; i < headers.size(); i++) {
                put(wire, headers.getName(i));
                put(wire, headers.getValue(i));
            }
            if (metadata.size() + output.size() > RESPONSE_LIMIT) {
                throw new IOException("Ultrafast starter response exceeds 16 MiB");
            }
            output.writeTo(wire);
        }
        return metadata.toByteArray();
    }

    @Override
    public int doRead(ApplicationBufferHandler handler) {
        if (!body.hasRemaining()) {
            return -1;
        }
        int length = body.remaining();
        handler.setByteBuffer(body.slice());
        body.position(body.limit());
        return length;
    }

    @Override public int available() { return body.remaining(); }

    @Override
    public int doWrite(ByteBuffer source) throws IOException {
        int size = source.remaining();
        if (size > RESPONSE_LIMIT - output.size()) {
            aborted = true;
            throw new IOException("Ultrafast starter response exceeds 16 MiB");
        }
        if (source.hasArray()) {
            output.write(source.array(), source.arrayOffset() + source.position(), size);
            source.position(source.limit());
        } else {
            byte[] bytes = new byte[size];
            source.get(bytes);
            output.write(bytes);
        }
        return size;
    }

    @Override public long getBytesWritten() { return output.size(); }

    @Override
    public void action(ActionCode code, Object parameter) {
        switch (code) {
            case COMMIT -> response.setCommitted(true);
            case CLOSE_NOW -> aborted = true;
            case IS_ERROR -> ((AtomicBoolean) parameter).set(aborted);
            case IS_IO_ALLOWED -> ((AtomicBoolean) parameter).set(!aborted);
            case AVAILABLE -> request.setAvailable(available());
            case REQUEST_BODY_FULLY_READ -> ((AtomicBoolean) parameter).set(!body.hasRemaining());
            case IS_TRAILER_FIELDS_READY -> ((AtomicBoolean) parameter).set(!body.hasRemaining());
            case IS_TRAILER_FIELDS_SUPPORTED, ASYNC_IS_ASYNC, ASYNC_IS_STARTED, ASYNC_IS_COMPLETING,
                    ASYNC_IS_DISPATCHING, ASYNC_IS_TIMINGOUT, ASYNC_IS_ERROR -> ((AtomicBoolean) parameter).set(false);
            case SERVLET_CONNECTION -> {
                @SuppressWarnings("unchecked")
                var reference = (java.util.concurrent.atomic.AtomicReference<ServletConnection>) parameter;
                reference.set(new ServletConnection() {
                    @Override public String getConnectionId() { return request.remoteAddr() + ":" + request.getRemotePort(); }
                    @Override public String getProtocol() { return request.protocol().toString(); }
                    @Override public String getProtocolConnectionId() { return ""; }
                    @Override public boolean isSecure() { return false; }
                });
            }
            case ASYNC_START, ASYNC_DISPATCH, ASYNC_DISPATCHED, ASYNC_RUN, ASYNC_COMPLETE, ASYNC_TIMEOUT,
                    ASYNC_ERROR, ASYNC_SETTIMEOUT, ASYNC_POST_PROCESS, UPGRADE, NB_READ_INTEREST,
                    NB_WRITE_INTEREST, DISPATCH_READ, DISPATCH_WRITE, DISPATCH_ERROR, DISPATCH_EXECUTE,
                    REQ_SET_BODY_REPLAY, EARLY_HINTS -> throw new UnsupportedOperationException(
                            "Ultrafast starter does not support servlet action " + code);
            // Endpoint data is populated up front; Hyper manages request framing and 100-continue.
            case ACK, CLOSE, CLIENT_FLUSH, DISABLE_SWALLOW_INPUT, REQ_HOST_ATTRIBUTE,
                    REQ_HOST_ADDR_ATTRIBUTE, REQ_PEER_ADDR_ATTRIBUTE, REQ_SSL_ATTRIBUTE, REQ_SSL_CERTIFICATE,
                    REQ_REMOTEPORT_ATTRIBUTE, REQ_LOCALPORT_ATTRIBUTE, REQ_LOCAL_ADDR_ATTRIBUTE,
                    REQ_LOCAL_NAME_ATTRIBUTE, PROTOCOL_REQUEST_ID -> { }
        }
    }

    private static byte[] field(ByteBuffer frame) {
        int length = frame.getInt();
        if (length < 0 || length > frame.remaining()) {
            throw new IllegalArgumentException("Invalid request field length");
        }
        byte[] bytes = new byte[length];
        frame.get(bytes);
        return bytes;
    }

    private static String text(ByteBuffer frame) {
        return new String(field(frame), StandardCharsets.ISO_8859_1);
    }

    private static void set(MessageBytes value, byte[] bytes) {
        value.setBytes(bytes, 0, bytes.length);
    }

    private static void put(DataOutputStream wire, MessageBytes value) throws IOException {
        value.toBytes();
        var bytes = value.getByteChunk();
        wire.writeInt(bytes.getLength());
        wire.write(bytes.getBuffer(), bytes.getStart(), bytes.getLength());
    }
}
