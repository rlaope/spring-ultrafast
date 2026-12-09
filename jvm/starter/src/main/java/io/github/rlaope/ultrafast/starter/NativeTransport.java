package io.github.rlaope.ultrafast.starter;

import static java.lang.foreign.ValueLayout.ADDRESS;
import static java.lang.foreign.ValueLayout.JAVA_INT;

import java.io.IOException;
import java.lang.foreign.Arena;
import java.lang.foreign.FunctionDescriptor;
import java.lang.foreign.Linker;
import java.lang.foreign.MemorySegment;
import java.lang.foreign.SymbolLookup;
import java.lang.invoke.MethodHandle;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.MethodType;
import java.net.BindException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;

final class NativeTransport implements AutoCloseable {
    private static final Linker LINKER = Linker.nativeLinker();
    private static final SymbolLookup SYMBOLS = loadLibrary();
    private static final MethodHandle START = function("uf_start", FunctionDescriptor.of(ADDRESS, ADDRESS, JAVA_INT,
            JAVA_INT, ADDRESS));
    private static final MethodHandle PORT = function("uf_port", FunctionDescriptor.of(JAVA_INT, ADDRESS));
    private static final MethodHandle PAUSE = function("uf_pause", FunctionDescriptor.ofVoid(ADDRESS));
    private static final MethodHandle STOP = function("uf_stop", FunctionDescriptor.ofVoid(ADDRESS));
    private static final MethodHandle REPLY = function("uf_reply", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS,
            JAVA_INT));
    private static final FunctionDescriptor DISPATCH = FunctionDescriptor.ofVoid(ADDRESS, JAVA_INT, ADDRESS);

    private final Arena callbackArena = Arena.ofShared();
    private MemorySegment handle = MemorySegment.NULL;

    NativeTransport(String address, int port, HyperProtocol protocol) throws IOException {
        try (Arena input = Arena.ofConfined()) {
            var bytes = address.getBytes(StandardCharsets.US_ASCII);
            var callback = MethodHandles.lookup().findVirtual(HyperProtocol.class, "dispatch",
                    MethodType.methodType(void.class, MemorySegment.class, int.class, MemorySegment.class));
            var stub = LINKER.upcallStub(callback.bindTo(protocol), DISPATCH, callbackArena);
            handle = (MemorySegment) START.invokeExact(copy(input, bytes), bytes.length, port, stub);
            if (MemorySegment.NULL.equals(handle)) {
                throw new BindException("Cannot start Ultrafast HTTP listener on " + address + ":" + port
                        + " (see native stderr)");
            }
        } catch (Throwable failure) {
            close();
            if (failure instanceof IOException io) {
                throw io;
            }
            throw new IllegalStateException("Cannot start the Ultrafast native transport", failure);
        }
    }

    int port() {
        try {
            return (int) PORT.invokeExact(handle);
        } catch (Throwable failure) {
            throw new IllegalStateException("Cannot read the Ultrafast listener port", failure);
        }
    }

    void pause() {
        invoke(PAUSE);
    }

    @Override
    public void close() {
        // Rust joins the listener and all in-flight callbacks before the shared arena closes.
        invoke(STOP);
        handle = MemorySegment.NULL;
        callbackArena.close();
    }

    private void invoke(MethodHandle function) {
        if (!MemorySegment.NULL.equals(handle)) {
            try {
                function.invokeExact(handle);
            } catch (Throwable failure) {
                throw new IllegalStateException("Ultrafast listener lifecycle failed", failure);
            }
        }
    }

    static void reply(MemorySegment slot, byte[] frame) throws Throwable {
        try (Arena arena = Arena.ofConfined()) {
            if ((int) REPLY.invokeExact(slot, copy(arena, frame), frame.length) != 1) {
                throw new IllegalStateException("Native transport rejected the servlet response");
            }
        }
    }

    private static MemorySegment copy(Arena arena, byte[] bytes) {
        var nativeBytes = arena.allocate(bytes.length);
        nativeBytes.copyFrom(MemorySegment.ofArray(bytes));
        return nativeBytes;
    }

    private static MethodHandle function(String name, FunctionDescriptor descriptor) {
        return LINKER.downcallHandle(SYMBOLS.find(name).orElseThrow(), descriptor);
    }

    private static SymbolLookup loadLibrary() {
        String library = System.mapLibraryName("ultrafast_starter");
        Path temporary = null;
        try (var resource = NativeTransport.class.getResourceAsStream("/META-INF/ultrafast/" + library)) {
            if (resource == null) {
                throw new IOException("No bundled " + library + " for this OS; build the starter on the target OS and architecture");
            }
            temporary = Files.createTempFile("ultrafast-", "-" + library);
            temporary.toFile().deleteOnExit();
            Files.copy(resource, temporary, java.nio.file.StandardCopyOption.REPLACE_EXISTING);
            return SymbolLookup.libraryLookup(temporary, Arena.global());
        } catch (IOException | IllegalArgumentException failure) {
            throw new IllegalStateException("Cannot load the Ultrafast native transport", failure);
        }
    }
}
