package org.springframework.samples.petclinic.xml;

import java.nio.charset.StandardCharsets;
import org.springframework.http.MediaType;
import org.springframework.http.converter.xml.Jaxb2RootElementHttpMessageConverter;
import org.springframework.mock.http.MockHttpOutputMessage;

public class XmlOracle {
    public static String marshal(Object value) throws Exception {
        var output = new MockHttpOutputMessage();
        new Jaxb2RootElementHttpMessageConverter().write(value, MediaType.APPLICATION_XML, output);
        return output.getBodyAsString(StandardCharsets.UTF_8);
    }
}
