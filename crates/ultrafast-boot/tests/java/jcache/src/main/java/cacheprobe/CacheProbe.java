package cacheprobe;

import javax.cache.Cache;
import javax.cache.CacheException;
import javax.cache.CacheManager;
import javax.cache.configuration.CompleteConfiguration;
import javax.cache.configuration.Configuration;
import javax.cache.configuration.MutableConfiguration;

import org.springframework.boot.SpringApplication;
import org.springframework.boot.autoconfigure.SpringBootApplication;
import org.springframework.boot.cache.autoconfigure.JCacheManagerCustomizer;
import org.springframework.cache.annotation.Cacheable;
import org.springframework.cache.annotation.EnableCaching;
import org.springframework.context.annotation.Bean;
import org.springframework.stereotype.Service;
import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.PathVariable;
import org.springframework.web.bind.annotation.RestController;

@SpringBootApplication
public class CacheProbe {
    public static void main(String[] args) {
        SpringApplication.run(CacheProbe.class, args);
    }
}

@org.springframework.context.annotation.Configuration(proxyBeanMethods = false)
@EnableCaching
class CacheSetup {
    int calls;
    boolean duplicate;
    boolean reportsStatistics;
    boolean secondReportsStatistics;

    @Bean
    public JCacheManagerCustomizer customizeCaches() {
        return manager -> customize(manager);
    }

    private void customize(CacheManager manager) {
        calls++;
        Cache<Object, Object> first = manager.createCache("scores", configuration());
        Cache<Object, Object> second = manager.createCache("uncounted", new MutableConfiguration<>()
            .setStatisticsEnabled(true).setStatisticsEnabled(false));
        reportsStatistics = first.getConfiguration(CompleteConfiguration.class).isStatisticsEnabled();
        secondReportsStatistics = second.getConfiguration(CompleteConfiguration.class).isStatisticsEnabled();
        try {
            manager.createCache("scores", configuration());
        } catch (CacheException expected) {
            duplicate = true;
        }
    }

    private Configuration<Object, Object> configuration() {
        return new MutableConfiguration<>().setStatisticsEnabled(true);
    }
}

@Service
class Scores {
    private int calls;

    @Cacheable("scores")
    public int score(long id) {
        return ++calls;
    }
}

@RestController
class CacheStatus {
    private final CacheSetup setup;
    private final Scores scores;

    CacheStatus(CacheSetup setup, Scores scores) {
        this.setup = setup;
        this.scores = scores;
    }

    @GetMapping("/cache/{id}")
    public String status(@PathVariable("id") long id) {
        return setup.calls + ":" + setup.duplicate + ":" + setup.reportsStatistics
            + ":" + setup.secondReportsStatistics + ":" + scores.score(id);
    }
}
