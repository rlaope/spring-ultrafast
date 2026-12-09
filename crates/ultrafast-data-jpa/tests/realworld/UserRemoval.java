package io.github.raeperd.realworld.domain.user;

import org.springframework.data.repository.Repository;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;

interface UserRemovalRepository extends Repository<User, Long> {
    void deleteUserByProfileUserName(UserName userName);
}

@Service
public class UserRemoval {
    private final UserRemovalRepository deletes;
    private final UserRepository users;

    UserRemoval(UserRemovalRepository deletes, UserRepository users) {
        this.deletes = deletes;
        this.users = users;
    }

    @Transactional
    public void deleteFollowingGraph() {
        deletes.deleteUserByProfileUserName(new UserName("Cascade Owner"));
    }

    @Transactional(readOnly = true)
    public String followingGraphIsGone() {
        return users.findById(7002L).isEmpty() + ":" + users.findById(7003L).isEmpty();
    }
}
