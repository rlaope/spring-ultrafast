package io.github.raeperd.realworld.domain.article;

import jakarta.persistence.Column;
import jakarta.persistence.Entity;
import jakarta.persistence.EntityListeners;
import jakarta.persistence.GeneratedValue;
import jakarta.persistence.GenerationType;
import jakarta.persistence.Id;
import jakarta.persistence.Table;
import java.time.Instant;
import java.util.Optional;
import org.springframework.data.annotation.CreatedDate;
import org.springframework.data.jpa.domain.support.AuditingEntityListener;
import org.springframework.data.repository.Repository;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;

@Entity
@Table(name = "audit_probe")
@EntityListeners(AuditingEntityListener.class)
class AuditProbeRow {
    @Id
    @GeneratedValue(strategy = GenerationType.IDENTITY)
    Long id;

    @Column(name = "created_at")
    @CreatedDate
    Instant createdAt;
}

interface AuditProbeRepository extends Repository<AuditProbeRow, Long> {
    Optional<AuditProbeRow> findById(Long id);
}

@Service
public class AuditPrecision {
    private final AuditProbeRepository rows;

    AuditPrecision(AuditProbeRepository rows) {
        this.rows = rows;
    }

    @Transactional
    public void write(long second, long nanos) {
        // CreatedDate is not touched by an update. This gives the storage seam
        // deterministic nanoseconds without substituting the application's clock.
        rows.findById(1L).orElseThrow().createdAt = Instant.ofEpochSecond(second, nanos);
    }

    @Transactional(readOnly = true)
    public String read() {
        return rows.findById(1L).orElseThrow().createdAt.toString();
    }
}