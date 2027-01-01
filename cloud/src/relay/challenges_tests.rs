use super::*;
use crate::{api_models::ClientKind, relay::devices::test_proof};
use chrono::Utc;

fn login(account: Uuid) -> AuthContext {
    AuthContext {
        account_id: account,
        family_id: Uuid::new_v4(),
        client_id: "pc".into(),
        client_kind: ClientKind::Runtime,
        auth_time: Utc::now(),
        scopes: vec!["relay:grant".into()],
    }
}
fn device(seed: u8) -> (PrivateKey, Vec<u8>) {
    let key = PrivateKey::from_private_key(&X25519, &[seed; 32]).unwrap();
    let public = key.compute_public_key().unwrap().as_ref().to_vec();
    (key, public)
}
fn answer(
    challenges: &DeviceChallenges,
    auth: &AuthContext,
    signer: &PrivateKey,
    approved: &[u8],
) -> DeviceProof {
    let challenge = challenges
        .issue(auth, Purpose::RelayGrant, approved)
        .unwrap();
    let server = URL_SAFE_NO_PAD.decode(&challenge.public_key).unwrap();
    let id = challenge.challenge_id.to_string();
    let account = auth.account_id.to_string();
    let fields = [
        id.as_str(),
        account.as_str(),
        "pc",
        RELAY_GRANT_PURPOSE,
        "pc",
        "runtime",
    ];
    DeviceProof {
        challenge_id: challenge.challenge_id,
        proof: test_proof(signer, &server, &fields).unwrap(),
    }
}
fn check(
    challenges: &DeviceChallenges,
    auth: &AuthContext,
    proof: &DeviceProof,
    approved: &[u8],
) -> bool {
    challenges
        .verify_relay_grant(auth, proof, approved, "pc", "runtime")
        .is_ok()
}

#[test]
fn a_proof_works_once_and_only_for_what_it_was_made() {
    let challenges = DeviceChallenges::default();
    let auth = login(Uuid::new_v4());
    let (key, public) = device(1);

    let proof = answer(&challenges, &auth, &key, &public);
    assert!(check(&challenges, &auth, &proof, &public));
    assert!(!check(&challenges, &auth, &proof, &public));

    // Another key, another login, another runtime, role or purpose.
    let wrong = answer(&challenges, &auth, &device(2).0, &public);
    assert!(!check(&challenges, &auth, &wrong, &public));
    let proof = answer(&challenges, &auth, &key, &public);
    assert!(!check(
        &challenges,
        &login(auth.account_id),
        &proof,
        &public
    ));
    let proof = answer(&challenges, &auth, &key, &public);
    assert!(challenges
        .verify_relay_grant(&auth, &proof, &public, "other", "peer")
        .is_err());
    let proof = answer(&challenges, &auth, &key, &public);
    assert!(challenges
        .verify(
            &auth,
            Purpose::DeviceChange,
            &public,
            proof.challenge_id,
            &proof.proof,
            &[RELAY_GRANT_PURPOSE, "pc", "runtime"],
        )
        .is_err());
}

#[test]
fn a_changed_key_voids_the_challenge_and_the_earlier_proof() {
    let challenges = DeviceChallenges::default();
    let auth = login(Uuid::new_v4());
    let (key, public) = device(1);
    let (_, rotated) = device(2);
    let proof = answer(&challenges, &auth, &key, &public);
    assert!(!check(&challenges, &auth, &proof, &rotated));

    challenges.record_proven(&auth, &public).unwrap();
    assert!(challenges.has_proven(&auth, &public).unwrap());
    assert!(!challenges.has_proven(&auth, &rotated).unwrap());
    assert!(!challenges
        .has_proven(&login(auth.account_id), &public)
        .unwrap());
}

#[test]
fn another_login_under_the_same_device_keeps_its_own_challenge() {
    let challenges = DeviceChallenges::default();
    let account = Uuid::new_v4();
    let (owner, other) = (login(account), login(account));
    let (key, public) = device(1);
    let proof = answer(&challenges, &owner, &key, &public);
    challenges
        .issue(&other, Purpose::RelayGrant, &public)
        .unwrap();
    assert!(check(&challenges, &owner, &proof, &public));
}
