package servletprobe;

import jakarta.xml.bind.annotation.XmlElement;
import jakarta.xml.bind.annotation.XmlRootElement;
import java.util.ArrayList;
import java.util.List;
import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.RestController;

@RestController
class BodyProbe {
    @GetMapping("/bean-body")
    BeanBody body() {
        BeanBody response = new BeanBody();
        BeanEntry entry = new BeanEntry();
        entry.setLabel("Un & deux");
        response.getEntries().add(entry);
        return response;
    }
}

@XmlRootElement
class BeanBody {
    private final List<BeanEntry> entries = new ArrayList<>();

    @XmlElement
    public List<BeanEntry> getEntries() { return entries; }
}

class BeanEntry {
    private String label;
    public int getDerived() { return 3; }
    public String getLabel() { return label; }
    public void setLabel(String label) { this.label = label; }
}
