/*
 * pqbench: the cost of post-quantum cryptography on a device, measured with OpenSSL.
 * Part of PocketLattice.
 *
 * Measures the primitives (ML-KEM-768, ML-DSA-65, X25519, ECDSA P-256,
 * AES-256-GCM, HKDF-SHA256) and the device's protocol operations:
 *
 *   attest      = sign(payload) ; encapsulate to the service key ; HKDF ; AES-GCM seal of <payload, signature>
 *   open_signed = decapsulate ; HKDF ; AES-GCM open of <reply, signature> ; verify the master signature
 *   open_bound  = decapsulate ; HKDF over both secrets ; AES-GCM open of the reply
 *
 * for the post-quantum suite (ML-KEM-768 + ML-DSA-65) and the classical one
 * (X25519 DHKEM + ECDSA P-256). Every call is timed on its own with
 * CLOCK_MONOTONIC.
 *
 * Output: one JSON object per line on stdout (so a caller can follow progress):
 *   {"type":"start","openssl":...,"iterations":N,"body_bytes":256,"label":...}
 *   {"type":"op","name":"ML-DSA-65|sign","n":N,"median_us":...,...,"samples_ns":[...]}   one per operation, samples in call order
 *   {"type":"end","ops":K}
 *
 * The program reads nothing from the device and writes nothing but stdout.
 *
 * Build: see native/build.sh        Run: ./pqbench [iterations] [label]
 */
#include <openssl/core_names.h>
#include <openssl/err.h>
#include <openssl/evp.h>
#include <openssl/kdf.h>
#include <openssl/params.h>
#include <openssl/rand.h>
#include <openssl/opensslv.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#define DIE(msg) do { fprintf(stderr, "error: %s\n", msg); ERR_print_errors_fp(stderr); exit(1); } while (0)
#define CHECK(x, msg) do { if ((x) <= 0) DIE(msg); } while (0)

static int ITER = 400;
static const unsigned char CTX_REQ[] = "pocketlattice/v1/request";
static const unsigned char CTX_REP[] = "pocketlattice/v1/reply";

static uint64_t now_ns(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (uint64_t)t.tv_sec * 1000000000ull + (uint64_t)t.tv_nsec;
}

static int cmp_u64(const void *a, const void *b) {
    uint64_t x = *(const uint64_t *)a, y = *(const uint64_t *)b;
    return x < y ? -1 : x > y;
}

static int n_ops = 0;
static void report(const char *name, uint64_t *ns, int n) {
    uint64_t *sorted = malloc(sizeof(uint64_t) * n);
    memcpy(sorted, ns, sizeof(uint64_t) * n);
    qsort(sorted, n, sizeof(uint64_t), cmp_u64);
    double sum = 0;
    for (int i = 0; i < n; i++) sum += ns[i];
#define Q(p) (sorted[(int)((p) * (n - 1))] / 1000.0)
    printf("{\"type\":\"op\",\"name\":\"%s\",\"n\":%d,\"median_us\":%.2f,\"mean_us\":%.2f,\"p05_us\":%.2f,\"p25_us\":%.2f,"
           "\"p75_us\":%.2f,\"p95_us\":%.2f,\"p99_us\":%.2f,\"min_us\":%.2f,\"max_us\":%.2f,\"samples_ns\":[",
           name, n, Q(0.5), sum / n / 1000.0, Q(0.05), Q(0.25), Q(0.75), Q(0.95), Q(0.99), sorted[0] / 1000.0, sorted[n - 1] / 1000.0);
#undef Q
    for (int i = 0; i < n; i++) printf(i ? ",%llu" : "%llu", (unsigned long long)ns[i]);
    printf("]}\n");
    fflush(stdout);
    free(sorted);
    n_ops++;
}

/* ---------------------------------------------------------------- keys */
static EVP_PKEY *keygen(const char *alg) {
    EVP_PKEY *k = NULL;
    EVP_PKEY_CTX *c;
    if (strcmp(alg, "P-256") == 0) {
        c = EVP_PKEY_CTX_new_from_name(NULL, "EC", NULL);
        CHECK(EVP_PKEY_keygen_init(c), "ec keygen init");
        CHECK(EVP_PKEY_CTX_set_group_name(c, "P-256"), "ec group");
    } else {
        c = EVP_PKEY_CTX_new_from_name(NULL, alg, NULL);
        if (!c) DIE(alg);
        CHECK(EVP_PKEY_keygen_init(c), "keygen init");
    }
    CHECK(EVP_PKEY_generate(c, &k), "keygen");
    EVP_PKEY_CTX_free(c);
    return k;
}

/* ---------------------------------------------------------------- KEM */
static void kem_encaps(EVP_PKEY *pub, unsigned char *ct, size_t *ctlen, unsigned char *ss, size_t *sslen) {
    EVP_PKEY_CTX *c = EVP_PKEY_CTX_new_from_pkey(NULL, pub, NULL);
    CHECK(EVP_PKEY_encapsulate_init(c, NULL), "encaps init");
    CHECK(EVP_PKEY_encapsulate(c, ct, ctlen, ss, sslen), "encaps");
    EVP_PKEY_CTX_free(c);
}

static void kem_decaps(EVP_PKEY *priv, const unsigned char *ct, size_t ctlen, unsigned char *ss, size_t *sslen) {
    EVP_PKEY_CTX *c = EVP_PKEY_CTX_new_from_pkey(NULL, priv, NULL);
    CHECK(EVP_PKEY_decapsulate_init(c, NULL), "decaps init");
    CHECK(EVP_PKEY_decapsulate(c, ss, sslen, ct, ctlen), "decaps");
    EVP_PKEY_CTX_free(c);
}

/* X25519 DHKEM: ephemeral key, DH with the recipient, ciphertext = ephemeral public key */
static void dh_derive(EVP_PKEY *priv, EVP_PKEY *peer, unsigned char *ss, size_t *sslen) {
    EVP_PKEY_CTX *c = EVP_PKEY_CTX_new_from_pkey(NULL, priv, NULL);
    CHECK(EVP_PKEY_derive_init(c), "derive init");
    CHECK(EVP_PKEY_derive_set_peer(c, peer), "derive peer");
    CHECK(EVP_PKEY_derive(c, ss, sslen), "derive");
    EVP_PKEY_CTX_free(c);
}

static void dhkem_encaps(EVP_PKEY *pub, unsigned char *ct, size_t *ctlen, unsigned char *ss, size_t *sslen) {
    EVP_PKEY *eph = keygen("X25519");
    dh_derive(eph, pub, ss, sslen);
    CHECK(EVP_PKEY_get_raw_public_key(eph, ct, ctlen), "raw pub");
    EVP_PKEY_free(eph);
}

static void dhkem_decaps(EVP_PKEY *priv, const unsigned char *ct, size_t ctlen, unsigned char *ss, size_t *sslen) {
    EVP_PKEY *peer = EVP_PKEY_new_raw_public_key_ex(NULL, "X25519", NULL, ct, ctlen);
    if (!peer) DIE("peer");
    dh_derive(priv, peer, ss, sslen);
    EVP_PKEY_free(peer);
}

/* ---------------------------------------------------------------- signatures */
static size_t do_sign(EVP_PKEY *k, int pq, const unsigned char *ctx, size_t ctxlen, const unsigned char *m, size_t mlen, unsigned char *sig) {
    EVP_MD_CTX *mc = EVP_MD_CTX_new();
    size_t siglen = 8192;
    if (pq) {
        OSSL_PARAM p[] = {OSSL_PARAM_construct_octet_string(OSSL_SIGNATURE_PARAM_CONTEXT_STRING, (void *)ctx, ctxlen), OSSL_PARAM_construct_end()};
        CHECK(EVP_DigestSignInit_ex(mc, NULL, NULL, NULL, NULL, k, p), "sign init");
    } else {
        CHECK(EVP_DigestSignInit_ex(mc, NULL, "SHA256", NULL, NULL, k, NULL), "ecdsa sign init");
    }
    CHECK(EVP_DigestSign(mc, sig, &siglen, m, mlen), "sign");
    EVP_MD_CTX_free(mc);
    return siglen;
}

static void do_verify(EVP_PKEY *k, int pq, const unsigned char *ctx, size_t ctxlen, const unsigned char *m, size_t mlen, const unsigned char *sig, size_t siglen) {
    EVP_MD_CTX *mc = EVP_MD_CTX_new();
    if (pq) {
        OSSL_PARAM p[] = {OSSL_PARAM_construct_octet_string(OSSL_SIGNATURE_PARAM_CONTEXT_STRING, (void *)ctx, ctxlen), OSSL_PARAM_construct_end()};
        CHECK(EVP_DigestVerifyInit_ex(mc, NULL, NULL, NULL, NULL, k, p), "verify init");
    } else {
        CHECK(EVP_DigestVerifyInit_ex(mc, NULL, "SHA256", NULL, NULL, k, NULL), "ecdsa verify init");
    }
    if (EVP_DigestVerify(mc, sig, siglen, m, mlen) != 1) DIE("signature did not verify");
    EVP_MD_CTX_free(mc);
}

/* ---------------------------------------------------------------- symmetric */
static void hkdf(const unsigned char *ikm, size_t ikmlen, const unsigned char *info, size_t infolen, unsigned char out[32]) {
    static EVP_KDF *kdf = NULL;
    if (!kdf) kdf = EVP_KDF_fetch(NULL, "HKDF", NULL);
    EVP_KDF_CTX *c = EVP_KDF_CTX_new(kdf);
    OSSL_PARAM p[] = {OSSL_PARAM_construct_utf8_string(OSSL_KDF_PARAM_DIGEST, "SHA256", 0),
                      OSSL_PARAM_construct_octet_string(OSSL_KDF_PARAM_KEY, (void *)ikm, ikmlen),
                      OSSL_PARAM_construct_octet_string(OSSL_KDF_PARAM_INFO, (void *)info, infolen),
                      OSSL_PARAM_construct_end()};
    CHECK(EVP_KDF_derive(c, out, 32, p), "hkdf");
    EVP_KDF_CTX_free(c);
}

static void gcm_seal(const unsigned char key[32], const unsigned char iv[12], const unsigned char *aad, int aadlen,
                     const unsigned char *pt, int ptlen, unsigned char *ct, unsigned char tag[16]) {
    EVP_CIPHER_CTX *c = EVP_CIPHER_CTX_new();
    int len;
    CHECK(EVP_EncryptInit_ex(c, EVP_aes_256_gcm(), NULL, key, iv), "gcm init");
    CHECK(EVP_EncryptUpdate(c, NULL, &len, aad, aadlen), "gcm aad");
    CHECK(EVP_EncryptUpdate(c, ct, &len, pt, ptlen), "gcm enc");
    CHECK(EVP_EncryptFinal_ex(c, ct + len, &len), "gcm final");
    CHECK(EVP_CIPHER_CTX_ctrl(c, EVP_CTRL_GCM_GET_TAG, 16, tag), "gcm tag");
    EVP_CIPHER_CTX_free(c);
}

static void gcm_open(const unsigned char key[32], const unsigned char iv[12], const unsigned char *aad, int aadlen,
                     const unsigned char *ct, int ctlen, const unsigned char tag[16], unsigned char *pt) {
    EVP_CIPHER_CTX *c = EVP_CIPHER_CTX_new();
    int len;
    CHECK(EVP_DecryptInit_ex(c, EVP_aes_256_gcm(), NULL, key, iv), "gcm init");
    CHECK(EVP_DecryptUpdate(c, NULL, &len, aad, aadlen), "gcm aad");
    CHECK(EVP_DecryptUpdate(c, pt, &len, ct, ctlen), "gcm dec");
    CHECK(EVP_CIPHER_CTX_ctrl(c, EVP_CTRL_GCM_SET_TAG, 16, (void *)tag), "gcm set tag");
    if (EVP_DecryptFinal_ex(c, pt + len, &len) != 1) DIE("gcm tag mismatch");
    EVP_CIPHER_CTX_free(c);
}

/* ---------------------------------------------------------------- protocol */
typedef struct {
    int pq;
    const char *name;
    EVP_PKEY *dsk, *msk, *dkS, *dkD; /* device signing, master signing, service KEM, device KEM */
} suite_t;

#define BODY 256
#define PAYLOAD (BODY + 140) /* hM, kid, hS, path, time, nonce, risks, length prefixes */

static unsigned char payload[PAYLOAD], hdr[19];

static void kem_enc(suite_t *s, EVP_PKEY *pub, unsigned char *ct, size_t *ctlen, unsigned char *ss, size_t *sslen) {
    if (s->pq) kem_encaps(pub, ct, ctlen, ss, sslen); else dhkem_encaps(pub, ct, ctlen, ss, sslen);
}
static void kem_dec(suite_t *s, EVP_PKEY *priv, const unsigned char *ct, size_t ctlen, unsigned char *ss, size_t *sslen) {
    if (s->pq) kem_decaps(priv, ct, ctlen, ss, sslen); else dhkem_decaps(priv, ct, ctlen, ss, sslen);
}

/* device: sign then seal one request; returns plaintext length */
static int attest(suite_t *s, unsigned char *ct, size_t *ctlen, unsigned char *sealed, unsigned char tag[16], unsigned char ss[32]) {
    unsigned char pt[PAYLOAD + 8192], key[32], iv[12], info[64 + 2048];
    size_t sslen = 32;
    RAND_bytes(payload + 100, 16); /* fresh nonce */
    memcpy(pt, payload, PAYLOAD);
    size_t siglen = do_sign(s->dsk, s->pq, CTX_REQ, sizeof(CTX_REQ) - 1, payload, PAYLOAD, pt + PAYLOAD);
    kem_enc(s, s->dkS, ct, ctlen, ss, &sslen);
    memcpy(info, hdr, sizeof hdr);
    memcpy(info + sizeof hdr, ct, *ctlen < 2048 ? *ctlen : 2048);
    hkdf(ss, sslen, info, sizeof hdr + (*ctlen < 2048 ? *ctlen : 2048), key);
    RAND_bytes(iv, 12);
    gcm_seal(key, iv, hdr, sizeof hdr, pt, (int)(PAYLOAD + siglen), sealed, tag);
    return (int)(PAYLOAD + siglen);
}

/* service side, untimed: build a sealed reply the device will open */
typedef struct { unsigned char ct[2048], body[8192], tag[16], iv[12]; size_t ctlen; int len; } reply_t;

static void make_reply(suite_t *s, int bound, const unsigned char req_ss[32], const unsigned char *req_ct, size_t req_ctlen, reply_t *r) {
    unsigned char pt[8192], ss[32], key[32], info[4200], ikm[64];
    size_t sslen = 32;
    int ptlen = BODY + 100;
    RAND_bytes(pt, ptlen);
    if (!bound) ptlen += (int)do_sign(s->msk, s->pq, CTX_REP, sizeof(CTX_REP) - 1, pt, BODY + 100, pt + BODY + 100);
    r->ctlen = sizeof r->ct;
    kem_enc(s, s->dkD, r->ct, &r->ctlen, ss, &sslen);
    size_t infolen = sizeof hdr + r->ctlen;
    memcpy(info, hdr, sizeof hdr);
    memcpy(info + sizeof hdr, r->ct, r->ctlen);
    if (bound) {
        memcpy(ikm, req_ss, 32);
        memcpy(ikm + 32, ss, 32);
        memcpy(info + infolen, req_ct, req_ctlen < 32 ? req_ctlen : 32);
        infolen += 32;
        hkdf(ikm, 64, info, infolen, key);
    } else {
        hkdf(ss, sslen, info, infolen, key);
    }
    RAND_bytes(r->iv, 12);
    gcm_seal(key, r->iv, hdr, sizeof hdr, pt, ptlen, r->body, r->tag);
    r->len = ptlen;
}

/* device: open a sealed reply (and verify the master signature in signed mode) */
static void open_reply(suite_t *s, int bound, const unsigned char req_ss[32], const unsigned char *req_ct, size_t req_ctlen, reply_t *r) {
    unsigned char pt[8192], ss[32], key[32], info[4200], ikm[64];
    size_t sslen = 32;
    kem_dec(s, s->dkD, r->ct, r->ctlen, ss, &sslen);
    size_t infolen = sizeof hdr + r->ctlen;
    memcpy(info, hdr, sizeof hdr);
    memcpy(info + sizeof hdr, r->ct, r->ctlen);
    if (bound) {
        memcpy(ikm, req_ss, 32);
        memcpy(ikm + 32, ss, 32);
        memcpy(info + infolen, req_ct, req_ctlen < 32 ? req_ctlen : 32);
        infolen += 32;
        hkdf(ikm, 64, info, infolen, key);
    } else {
        hkdf(ss, sslen, info, infolen, key);
    }
    gcm_open(key, r->iv, hdr, sizeof hdr, r->body, r->len, r->tag, pt);
    if (!bound) do_verify(s->msk, s->pq, CTX_REP, sizeof(CTX_REP) - 1, pt, BODY + 100, pt + BODY + 100, r->len - (BODY + 100));
}

/* ---------------------------------------------------------------- timing loops */
#define TIME(name, setup, body)                                        \
    do {                                                               \
        uint64_t *ns_ = malloc(sizeof(uint64_t) * ITER);               \
        for (int w_ = 0; w_ < ITER / 10 + 5; w_++) { setup; body; }    \
        for (int k_ = 0; k_ < ITER; k_++) {                            \
            setup;                                                     \
            uint64_t t0_ = now_ns();                                   \
            body;                                                      \
            ns_[k_] = now_ns() - t0_;                                  \
        }                                                              \
        report(name, ns_, ITER);                                       \
        free(ns_);                                                     \
    } while (0)

int main(int argc, char **argv) {
    if (argc > 1) ITER = atoi(argv[1]);
    if (ITER < 10) ITER = 10;
    if (ITER > 5000) ITER = 5000;
    char label[64] = "";
    if (argc > 2) { /* keep only characters that are safe inside a JSON string */
        size_t j = 0;
        for (const char *c = argv[2]; *c && j < sizeof label - 1; c++)
            if ((*c >= 'a' && *c <= 'z') || (*c >= 'A' && *c <= 'Z') || (*c >= '0' && *c <= '9') || *c == '-' || *c == '_' || *c == '.') label[j++] = *c;
        label[j] = 0;
    }
    RAND_bytes(payload, PAYLOAD);
    RAND_bytes(hdr, sizeof hdr);

printf("{\"type\":\"start\",\"label\":\"%s\",\"openssl\":\"%s\",\"iterations\":%d,\"body_bytes\":%d}\n", label,
           OpenSSL_version(OPENSSL_VERSION), ITER, BODY);
    fflush(stdout);

    unsigned char ct[2048], ss[64], ss2[64], sig[8192], msg[300], sealed[16384], tag[16];
    size_t ctlen, sslen, siglen;
    RAND_bytes(msg, sizeof msg);

    /* ---- primitives */
    const char *kems[] = {"ML-KEM-768", "X25519"};
    for (int i = 0; i < 2; i++) {
        int pq = i == 0;
        char n[64];
        EVP_PKEY *k = keygen(kems[i]);
        snprintf(n, sizeof n, "%s|keygen", kems[i]);
        TIME(n, EVP_PKEY *tmp = NULL, tmp = keygen(kems[i]); EVP_PKEY_free(tmp));
        snprintf(n, sizeof n, "%s|encaps", kems[i]);
        TIME(n, ctlen = sizeof ct; sslen = 64, if (pq) kem_encaps(k, ct, &ctlen, ss, &sslen); else dhkem_encaps(k, ct, &ctlen, ss, &sslen));
        snprintf(n, sizeof n, "%s|decaps", kems[i]);
        TIME(n, ctlen = sizeof ct; sslen = 64; if (pq) kem_encaps(k, ct, &ctlen, ss, &sslen); else dhkem_encaps(k, ct, &ctlen, ss, &sslen); sslen = 64,
             if (pq) kem_decaps(k, ct, ctlen, ss2, &sslen); else dhkem_decaps(k, ct, ctlen, ss2, &sslen));
        EVP_PKEY_free(k);
    }
    const char *sigs[] = {"ML-DSA-65", "P-256"};
    for (int i = 0; i < 2; i++) {
        int pq = i == 0;
        char n[64];
        EVP_PKEY *k = keygen(sigs[i]);
        snprintf(n, sizeof n, "%s|keygen", pq ? "ML-DSA-65" : "ECDSA-P256");
        TIME(n, EVP_PKEY *tmp = NULL, tmp = keygen(sigs[i]); EVP_PKEY_free(tmp));
        snprintf(n, sizeof n, "%s|sign", pq ? "ML-DSA-65" : "ECDSA-P256");
        TIME(n, , siglen = do_sign(k, pq, CTX_REQ, sizeof(CTX_REQ) - 1, msg, sizeof msg, sig));
        siglen = do_sign(k, pq, CTX_REQ, sizeof(CTX_REQ) - 1, msg, sizeof msg, sig);
        snprintf(n, sizeof n, "%s|verify", pq ? "ML-DSA-65" : "ECDSA-P256");
        TIME(n, , do_verify(k, pq, CTX_REQ, sizeof(CTX_REQ) - 1, msg, sizeof msg, sig, siglen));
        EVP_PKEY_free(k);
    }
    {
        unsigned char key[32], iv[12], pt[4096], out[4096];
        RAND_bytes(key, 32); RAND_bytes(iv, 12); RAND_bytes(pt, sizeof pt);
        TIME("AES-256-GCM/4096B|seal", , gcm_seal(key, iv, hdr, sizeof hdr, pt, 4096, out, tag));
        TIME("HKDF-SHA256|derive", , hkdf(key, 32, pt, 1150, ss));
    }

    /* ---- protocol operations */
    for (int pq = 1; pq >= 0; pq--) {
        suite_t s = {pq, pq ? "pq-768-65" : "classical", NULL, NULL, NULL, NULL};
        s.dsk = keygen(pq ? "ML-DSA-65" : "P-256");
        s.msk = keygen(pq ? "ML-DSA-65" : "P-256");
        s.dkS = keygen(pq ? "ML-KEM-768" : "X25519");
        s.dkD = keygen(pq ? "ML-KEM-768" : "X25519");
        char n[64];
        unsigned char req_ss[32];
        size_t req_ctlen;
        reply_t rep;
        snprintf(n, sizeof n, "%s|attest", s.name);
        TIME(n, req_ctlen = sizeof ct, attest(&s, ct, &req_ctlen, sealed, tag, req_ss));
        for (int bound = 0; bound <= 1; bound++) {
            snprintf(n, sizeof n, "%s|open_reply_%s", s.name, bound ? "bound" : "signed");
            TIME(n, req_ctlen = sizeof ct; attest(&s, ct, &req_ctlen, sealed, tag, req_ss); make_reply(&s, bound, req_ss, ct, req_ctlen, &rep),
                 open_reply(&s, bound, req_ss, ct, req_ctlen, &rep));
        }
        EVP_PKEY_free(s.dsk); EVP_PKEY_free(s.msk); EVP_PKEY_free(s.dkS); EVP_PKEY_free(s.dkD);
    }
    printf("{\"type\":\"end\",\"ops\":%d}\n", n_ops);
    return 0;
}
