package io.github.rlaope.ultrafast.starter;

import org.apache.catalina.connector.Connector;
import org.springframework.beans.factory.config.BeanPostProcessor;
import org.springframework.boot.autoconfigure.AutoConfiguration;
import org.springframework.boot.autoconfigure.condition.ConditionalOnClass;
import org.springframework.boot.autoconfigure.condition.ConditionalOnWebApplication;
import org.springframework.boot.tomcat.TomcatWebServerFactory;
import org.springframework.boot.tomcat.servlet.TomcatServletWebServerFactory;
import org.springframework.boot.web.server.Ssl;
import org.springframework.boot.web.server.servlet.ServletWebServerFactory;
import org.springframework.context.annotation.Bean;

/** Installs the Rust transport without replacing the servlet context or MVC configuration. */
@AutoConfiguration
@ConditionalOnWebApplication(type = ConditionalOnWebApplication.Type.SERVLET)
@ConditionalOnClass(TomcatServletWebServerFactory.class)
public class StarterAutoConfiguration {
    @Bean
    static BeanPostProcessor ultrafastHttpTransport() {
        return new BeanPostProcessor() {
            @Override
            public Object postProcessAfterInitialization(Object bean, String name) {
                if (!(bean instanceof ServletWebServerFactory)) {
                    return bean;
                }
                if (!(bean instanceof TomcatServletWebServerFactory tomcat)) {
                    throw unsupported("non-Tomcat servlet container");
                }
                if (!TomcatWebServerFactory.DEFAULT_PROTOCOL.equals(tomcat.getProtocol())
                        || !tomcat.getAdditionalConnectors().isEmpty()) {
                    throw unsupported("custom Tomcat protocol or additional connectors");
                }
                if (Ssl.isEnabled(tomcat.getSsl()) || tomcat.getHttp2() != null && tomcat.getHttp2().isEnabled()
                        || tomcat.getCompression() != null && tomcat.getCompression().getEnabled()) {
                    throw unsupported("TLS, HTTP/2, or HTTP compression");
                }
                tomcat.setProtocol(HyperProtocol.class.getName());
                tomcat.addConnectorCustomizers(connector -> customize(tomcat, connector));
                return bean;
            }
        };
    }

    private static void customize(TomcatServletWebServerFactory factory, Connector connector) {
        if (!(connector.getProtocolHandler() instanceof HyperProtocol protocol)) {
            throw unsupported("connector not using the Hyper protocol");
        }
        protocol.setAddress(factory.getAddress());
    }

    static IllegalStateException unsupported(String feature) {
        return new IllegalStateException("Ultrafast starter: unsupported " + feature);
    }
}
