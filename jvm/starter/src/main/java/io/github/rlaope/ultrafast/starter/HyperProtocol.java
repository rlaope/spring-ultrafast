package io.github.rlaope.ultrafast.starter;

import java.lang.foreign.MemorySegment;
import java.net.InetAddress;
import java.util.concurrent.Executor;
import java.util.concurrent.ScheduledExecutorService;

import org.apache.coyote.Adapter;
import org.apache.coyote.ProtocolHandler;
import org.apache.coyote.UltrafastExchange;
import org.apache.coyote.UpgradeProtocol;
import org.apache.juli.logging.Log;
import org.apache.juli.logging.LogFactory;
import org.apache.tomcat.util.net.SSLHostConfig;

/** Tomcat owns only the servlet container: this protocol handler opens no Java socket. */
public final class HyperProtocol implements ProtocolHandler {
    private static final Log LOG = LogFactory.getLog(HyperProtocol.class);
    private static final int MAX_FRAME = 11 * 1024 * 1024;
    private final ClassLoader appLoader = Thread.currentThread().getContextClassLoader();
    private volatile Adapter adapter;
    private Executor executor;
    private ScheduledExecutorService utilityExecutor;
    private InetAddress address;
    private int port = 8080;
    private int portOffset;
    private volatile int localPort = -1;
    private volatile String server;
    private NativeTransport listener;

    @Override public Adapter getAdapter() { return adapter; }
    @Override public void setAdapter(Adapter adapter) { this.adapter = adapter; }
    @Override public Executor getExecutor() { return executor; }
    @Override public void setExecutor(Executor executor) { this.executor = executor; }
    @Override public ScheduledExecutorService getUtilityExecutor() { return utilityExecutor; }
    @Override public void setUtilityExecutor(ScheduledExecutorService executor) { utilityExecutor = executor; }

    public int getPort() { return port; }
    public void setPort(int port) { this.port = port; }
    public int getPortOffset() { return portOffset; }
    public void setPortOffset(int portOffset) { this.portOffset = portOffset; }
    public InetAddress getAddress() { return address; }
    public void setAddress(InetAddress address) { this.address = address; }
    public String getServer() { return server; }
    public void setServer(String server) { this.server = server; }
    public int getLocalPort() { return localPort; }

    @Override public void init() { }

    @Override
    public synchronized void start() throws Exception {
        if (listener == null) {
            listener = new NativeTransport(address == null ? "::" : address.getHostAddress(), port + portOffset, this);
            localPort = listener.port();
            LOG.info("Ultrafast Hyper HTTP/1 listener started on port " + localPort);
        }
    }

    // Tomcat pauses admission before disposing the connector. A restart gets a new listener.
    @Override public synchronized void pause() { if (listener != null) { listener.pause(); } }
    @Override public void closeServerSocketGraceful() { pause(); }
    @Override public void resume() { throw StarterAutoConfiguration.unsupported("resuming a paused connector"); }
    @Override public long awaitConnectionsClose(long waitMillis) { return waitMillis; }

    @Override
    public synchronized void stop() {
        if (listener != null) {
            listener.close();
            listener = null;
            localPort = -1;
        }
    }

    @Override public void destroy() { stop(); }
    @Override public boolean isSendfileSupported() { return false; }
    @Override public void addSslHostConfig(SSLHostConfig config) { addSslHostConfig(config, false); }
    @Override public void addSslHostConfig(SSLHostConfig config, boolean replace) {
        throw StarterAutoConfiguration.unsupported("TLS");
    }
    @Override public SSLHostConfig[] findSslHostConfigs() { return new SSLHostConfig[0]; }
    @Override public void addUpgradeProtocol(UpgradeProtocol protocol) {
        throw StarterAutoConfiguration.unsupported("HTTP upgrade");
    }
    @Override public UpgradeProtocol[] findUpgradeProtocols() { return new UpgradeProtocol[0]; }

    @SuppressWarnings("unused") // FFM upcall, not a Java call site.
    void dispatch(MemorySegment input, int length, MemorySegment reply) {
        // A Throwable escaping an FFM upcall can terminate the entire JVM. The Rust
        // side sends an empty HTTP 500 when no valid response frame is provided.
        try {
            if (length < 0 || length > MAX_FRAME) {
                throw new IllegalArgumentException("Invalid request frame size");
            }
            Thread thread = Thread.currentThread();
            ClassLoader previous = thread.getContextClassLoader();
            try {
                thread.setContextClassLoader(appLoader);
                var exchange = new UltrafastExchange(input.reinterpret(length).asByteBuffer());
                NativeTransport.reply(reply, exchange.dispatch(adapter, server));
            } finally {
                thread.setContextClassLoader(previous);
            }
        } catch (Throwable failure) {
            try {
                LOG.error("Ultrafast servlet dispatch failed", failure);
            } catch (Throwable ignored) {
                // Logging must not unwind across FFM either.
            }
        }
    }
}
