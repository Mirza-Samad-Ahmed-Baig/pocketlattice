/*
 * pqbench: the cost of post-quantum cryptography on a device, measured with OpenSSL.
 * Part of PocketLattice.
 *
 *   ./pqbench [iterations] [label] [sets]
 *
 * sets is a comma-separated list; the default is "core".
 *
 *   core     ML-KEM-768, ML-DSA-65, X25519, ECDSA P-256, AES-256-GCM, HKDF-SHA256, and the
 *            device's protocol operations for the post-quantum and the classical suite:
 *              attest      = sign(payload) ; encapsulate to the service key ; HKDF ; AES-GCM seal of <payload, signature>
 *              open_signed = decapsulate ; HKDF ; AES-GCM open of <reply, signature> ; verify the master signature
 *              open_bound  = decapsulate ; HKDF over both secrets ; AES-GCM open of the reply
 *   params   the other parameter sets (ML-KEM-512 and -1024, ML-DSA-44 and -87), Ed25519,
 *            and SHA-256 and SHA3-256 on one kilobyte
 *   hybrid   X25519MLKEM768, ML-DSA-65 together with Ed25519 and with ECDSA P-256 (both
 *            signatures made and both checked), and the protocol operations for a hybrid suite
 *   slh      SLH-DSA-SHA2-128s and -128f, with few calls because they are slow
 *   tls      a whole TLS 1.3 handshake between a client and a server inside this program, with a
 *            certificate chain of three (root, intermediate, leaf): the time each side spends and
 *            the bytes each side sends, for classical, hybrid and post-quantum choices
 *   sparse   one attestation every quarter of a second, the way an app that is mostly idle
 *            calls it; the processor has slowed its clock between calls, so this is slower
 *            than the back-to-back figure
 *   sustain[:seconds]
 *            attests requests without a pause for the given time (default 60 s) and reports,
 *            every two seconds, how many it managed, the clock frequency of the core it ran
 *            on, and the temperature and battery readings the system exposes; ten idle
 *            seconds before and after give the baseline
 *
 * Every call is timed on its own with CLOCK_MONOTONIC.
 *
 * Output: one JSON object per line on stdout (so a caller can follow progress):
 *   {"type":"start","openssl":...,"iterations":N,"body_bytes":256,"label":...,"sets":...,
 *    "cpu_settings":...,"clock_res_ns":...,"timer_overhead_ns":...}
 *   {"type":"op","name":"ML-DSA-65|sign","n":N,"median_us":...,...,"samples_ns":[...]}   one per operation, samples in call order
 *   {"type":"size","alg":"ML-KEM-768","public_key":1184,"ciphertext":1088,"shared_secret":32}
 *   {"type":"skip","name":"X25519MLKEM768","reason":"not available in this OpenSSL"}
 *   {"type":"sustain_start",...}  {"type":"sustain","phase":"idle|load|rest","t_s":...,"calls":...,...}
 *   {"type":"end","ops":K,"max_rss_kb":...}
 *
 * The program writes nothing but stdout. It reads no file, except that the sustain set reads
 * the processor's clock frequency, temperature sensors and the battery's temperature, current
 * and voltage from /sys.
 *
 * Build: see native/build.sh
 */
#define _GNU_SOURCE
#include <openssl/core_names.h>
#include <openssl/err.h>
#include <openssl/evp.h>
#include <openssl/kdf.h>
#include <openssl/params.h>
#include <openssl/rand.h>
#include <openssl/ssl.h>
#include <openssl/x509.h>
#include <openssl/x509v3.h>
#include <openssl/crypto.h>
#include <openssl/opensslv.h>
#include <limits.h>
#include <sched.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/resource.h>
#include <time.h>

#define DIE(msg) do { fprintf(stderr, "error: %s\n", msg); ERR_print_errors_fp(stderr); exit(1); } while (0)
#define CHECK(x, msg) do { if ((x) <= 0) DIE(msg); } while (0)

static int ITER = 400;
static const char *SETS = "core";
enum { S_ECDSA = 0, S_PQ = 1, S_ED = 2 }; /* how a signature is requested from OpenSSL */
#define MLDSA65_SIG 3309

static int has_set(const char *name) {
    size_t n = strlen(name);
    for (const char *p = SETS; p && *p; p = strchr(p, ',') ? strchr(p, ',') + 1 : NULL)
        if (strncmp(p, name, n) == 0 && (p[n] == 0 || p[n] == ',' || p[n] == ':')) return 1;
    return 0;
}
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

static int available(const char *alg) {
    EVP_KEYMGMT *m = EVP_KEYMGMT_fetch(NULL, alg, NULL);
    if (!m) { ERR_clear_error(); printf("{\"type\":\"skip\",\"name\":\"%s\",\"reason\":\"not available in this OpenSSL\"}\n", alg); fflush(stdout); return 0; }
    EVP_KEYMGMT_free(m);
    return 1;
}

static size_t pub_len(EVP_PKEY *k) {
    size_t n = 0;
    if (EVP_PKEY_get_raw_public_key(k, NULL, &n) == 1) return n;
    unsigned char *p = NULL;
    n = EVP_PKEY_get1_encoded_public_key(k, &p);
    OPENSSL_free(p);
    ERR_clear_error();
    return n;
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
static void sig_init(EVP_MD_CTX *mc, EVP_PKEY *k, int mode, const unsigned char *ctx, size_t ctxlen, int verify) {
    OSSL_PARAM p[] = {OSSL_PARAM_construct_octet_string(OSSL_SIGNATURE_PARAM_CONTEXT_STRING, (void *)ctx, ctxlen), OSSL_PARAM_construct_end()};
    const char *md = mode == S_ECDSA ? "SHA256" : NULL;
    const OSSL_PARAM *params = mode == S_PQ ? p : NULL;
    if (verify) CHECK(EVP_DigestVerifyInit_ex(mc, NULL, md, NULL, NULL, k, params), "verify init");
    else CHECK(EVP_DigestSignInit_ex(mc, NULL, md, NULL, NULL, k, params), "sign init");
}

static size_t do_sign(EVP_PKEY *k, int mode, const unsigned char *ctx, size_t ctxlen, const unsigned char *m, size_t mlen, unsigned char *sig, size_t cap) {
    EVP_MD_CTX *mc = EVP_MD_CTX_new();
    size_t siglen = cap;
    sig_init(mc, k, mode, ctx, ctxlen, 0);
    CHECK(EVP_DigestSign(mc, sig, &siglen, m, mlen), "sign");
    EVP_MD_CTX_free(mc);
    return siglen;
}

static void do_verify(EVP_PKEY *k, int mode, const unsigned char *ctx, size_t ctxlen, const unsigned char *m, size_t mlen, const unsigned char *sig, size_t siglen) {
    EVP_MD_CTX *mc = EVP_MD_CTX_new();
    sig_init(mc, k, mode, ctx, ctxlen, 1);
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
enum { CLASSICAL = 0, PQ = 1, HYBRID = 2 };
typedef struct {
    int kind;
    const char *name;
    EVP_PKEY *dsk, *msk, *dkS, *dkD; /* device signing, master signing, service KEM, device KEM */
    EVP_PKEY *dsk2, *msk2;           /* hybrid only: the classical signing keys used next to the post-quantum ones */
} suite_t;

#define BODY 256
#define PAYLOAD (BODY + 140) /* hM, kid, hS, path, time, nonce, risks, length prefixes */
#define SIGMAX 8192

static unsigned char payload[PAYLOAD], hdr[19];

static void kem_enc(suite_t *s, EVP_PKEY *pub, unsigned char *ct, size_t *ctlen, unsigned char *ss, size_t *sslen) {
    if (s->kind == CLASSICAL) dhkem_encaps(pub, ct, ctlen, ss, sslen); else kem_encaps(pub, ct, ctlen, ss, sslen);
}
static void kem_dec(suite_t *s, EVP_PKEY *priv, const unsigned char *ct, size_t ctlen, unsigned char *ss, size_t *sslen) {
    if (s->kind == CLASSICAL) dhkem_decaps(priv, ct, ctlen, ss, sslen); else kem_decaps(priv, ct, ctlen, ss, sslen);
}
/* hybrid: the post-quantum signature followed by the classical one; both are made and both are checked */
static size_t suite_sign(suite_t *s, EVP_PKEY *k, EVP_PKEY *k2, const unsigned char *ctx, size_t ctxlen, const unsigned char *m, size_t mlen, unsigned char *sig) {
    if (s->kind == CLASSICAL) return do_sign(k, S_ECDSA, ctx, ctxlen, m, mlen, sig, SIGMAX);
    size_t n = do_sign(k, S_PQ, ctx, ctxlen, m, mlen, sig, SIGMAX);
    if (s->kind == HYBRID) n += do_sign(k2, S_ED, ctx, ctxlen, m, mlen, sig + n, SIGMAX - n);
    return n;
}
static void suite_verify(suite_t *s, EVP_PKEY *k, EVP_PKEY *k2, const unsigned char *ctx, size_t ctxlen, const unsigned char *m, size_t mlen, const unsigned char *sig, size_t siglen) {
    if (s->kind == CLASSICAL) { do_verify(k, S_ECDSA, ctx, ctxlen, m, mlen, sig, siglen); return; }
    if (s->kind == PQ) { do_verify(k, S_PQ, ctx, ctxlen, m, mlen, sig, siglen); return; }
    if (siglen <= MLDSA65_SIG) DIE("hybrid signature too short");
    do_verify(k, S_PQ, ctx, ctxlen, m, mlen, sig, MLDSA65_SIG);
    do_verify(k2, S_ED, ctx, ctxlen, m, mlen, sig + MLDSA65_SIG, siglen - MLDSA65_SIG);
}

/* device: sign then seal one request; returns plaintext length */
static int attest(suite_t *s, unsigned char *ct, size_t *ctlen, unsigned char *sealed, unsigned char tag[16], unsigned char ss[64], size_t *sslen) {
    unsigned char pt[PAYLOAD + SIGMAX], key[32], iv[12], info[64 + 2048];
    *sslen = 64;
    RAND_bytes(payload + 100, 16); /* fresh nonce */
    memcpy(pt, payload, PAYLOAD);
    size_t siglen = suite_sign(s, s->dsk, s->dsk2, CTX_REQ, sizeof(CTX_REQ) - 1, payload, PAYLOAD, pt + PAYLOAD);
    kem_enc(s, s->dkS, ct, ctlen, ss, sslen);
    memcpy(info, hdr, sizeof hdr);
    memcpy(info + sizeof hdr, ct, *ctlen < 2048 ? *ctlen : 2048);
    hkdf(ss, *sslen, info, sizeof hdr + (*ctlen < 2048 ? *ctlen : 2048), key);
    RAND_bytes(iv, 12);
    gcm_seal(key, iv, hdr, sizeof hdr, pt, (int)(PAYLOAD + siglen), sealed, tag);
    return (int)(PAYLOAD + siglen);
}

/* service side, untimed: build a sealed reply the device will open */
typedef struct { unsigned char ct[2048], body[SIGMAX + 1024], tag[16], iv[12]; size_t ctlen; int len; } reply_t;

/* the reply key: from the reply's shared secret alone (signed mode), or from both secrets (bound mode) */
static void reply_key(int bound, const unsigned char *req_ss, size_t req_sslen, const unsigned char *req_ct, size_t req_ctlen,
                      const unsigned char *ss, size_t sslen, const reply_t *r, unsigned char key[32]) {
    unsigned char info[4200], ikm[128];
    size_t infolen = sizeof hdr + r->ctlen;
    memcpy(info, hdr, sizeof hdr);
    memcpy(info + sizeof hdr, r->ct, r->ctlen);
    if (bound) {
        memcpy(ikm, req_ss, req_sslen);
        memcpy(ikm + req_sslen, ss, sslen);
        memcpy(info + infolen, req_ct, req_ctlen < 32 ? req_ctlen : 32);
        infolen += 32;
        hkdf(ikm, req_sslen + sslen, info, infolen, key);
    } else {
        hkdf(ss, sslen, info, infolen, key);
    }
}

static void make_reply(suite_t *s, int bound, const unsigned char *req_ss, size_t req_sslen, const unsigned char *req_ct, size_t req_ctlen, reply_t *r) {
    unsigned char pt[SIGMAX + 1024], ss[64], key[32];
    size_t sslen = 64;
    int ptlen = BODY + 100;
    RAND_bytes(pt, ptlen);
    if (!bound) ptlen += (int)suite_sign(s, s->msk, s->msk2, CTX_REP, sizeof(CTX_REP) - 1, pt, BODY + 100, pt + BODY + 100);
    r->ctlen = sizeof r->ct;
    kem_enc(s, s->dkD, r->ct, &r->ctlen, ss, &sslen);
    reply_key(bound, req_ss, req_sslen, req_ct, req_ctlen, ss, sslen, r, key);
    RAND_bytes(r->iv, 12);
    gcm_seal(key, r->iv, hdr, sizeof hdr, pt, ptlen, r->body, r->tag);
    r->len = ptlen;
}

/* device: open a sealed reply (and verify the master signature in signed mode) */
static void open_reply(suite_t *s, int bound, const unsigned char *req_ss, size_t req_sslen, const unsigned char *req_ct, size_t req_ctlen, reply_t *r) {
    unsigned char pt[SIGMAX + 1024], ss[64], key[32];
    size_t sslen = 64;
    kem_dec(s, s->dkD, r->ct, r->ctlen, ss, &sslen);
    reply_key(bound, req_ss, req_sslen, req_ct, req_ctlen, ss, sslen, r, key);
    gcm_open(key, r->iv, hdr, sizeof hdr, r->body, r->len, r->tag, pt);
    if (!bound) suite_verify(s, s->msk, s->msk2, CTX_REP, sizeof(CTX_REP) - 1, pt, BODY + 100, pt + BODY + 100, r->len - (BODY + 100));
}

/* ---------------------------------------------------------------- timing loops */
#define TIME_N(name, count, warm, setup, body)                         \
    do {                                                               \
        int n_ = (count);                                              \
        uint64_t *ns_ = malloc(sizeof(uint64_t) * n_);                 \
        for (int w_ = 0; w_ < (warm); w_++) { setup; body; }           \
        for (int k_ = 0; k_ < n_; k_++) {                              \
            setup;                                                     \
            uint64_t t0_ = now_ns();                                   \
            body;                                                      \
            ns_[k_] = now_ns() - t0_;                                  \
        }                                                              \
        report(name, ns_, n_);                                         \
        free(ns_);                                                     \
    } while (0)
#define WARM(n) ((n) >= 50 ? (n) / 10 + 5 : 1)
#define TIME(name, setup, body) TIME_N(name, ITER, WARM(ITER), setup, body)
#define AT_MOST(n) (ITER < (n) ? ITER : (n))

static unsigned char g_ct[2048], g_ss[64], g_ss2[64], g_sig[2 * SIGMAX + 20000], g_msg[300];

/* keygen, encapsulation and decapsulation of one KEM; dh selects the X25519 DHKEM construction */
static void bench_kem(const char *alg, int dh) {
    char n[64];
    size_t ctlen, sslen;
    EVP_PKEY *k = keygen(alg);
    ctlen = sizeof g_ct; sslen = 64;
    if (dh) dhkem_encaps(k, g_ct, &ctlen, g_ss, &sslen); else kem_encaps(k, g_ct, &ctlen, g_ss, &sslen);
    printf("{\"type\":\"size\",\"alg\":\"%s\",\"public_key\":%zu,\"ciphertext\":%zu,\"shared_secret\":%zu}\n", alg, pub_len(k), ctlen, sslen);
    snprintf(n, sizeof n, "%s|keygen", alg);
    TIME(n, EVP_PKEY *tmp = NULL, tmp = keygen(alg); EVP_PKEY_free(tmp));
    snprintf(n, sizeof n, "%s|encaps", alg);
    TIME(n, ctlen = sizeof g_ct; sslen = 64, if (dh) dhkem_encaps(k, g_ct, &ctlen, g_ss, &sslen); else kem_encaps(k, g_ct, &ctlen, g_ss, &sslen));
    snprintf(n, sizeof n, "%s|decaps", alg);
    TIME(n, ctlen = sizeof g_ct; sslen = 64; if (dh) dhkem_encaps(k, g_ct, &ctlen, g_ss, &sslen); else kem_encaps(k, g_ct, &ctlen, g_ss, &sslen); sslen = 64,
         if (dh) dhkem_decaps(k, g_ct, ctlen, g_ss2, &sslen); else kem_decaps(k, g_ct, ctlen, g_ss2, &sslen));
    EVP_PKEY_free(k);
}

/* keygen, signing and verification of one signature scheme; alg is OpenSSL's name, label ours */
static void bench_sig(const char *alg, const char *label, int mode, int n_keygen, int n_sign, int n_verify) {
    char n[64];
    size_t siglen;
    EVP_PKEY *k = keygen(alg);
    siglen = do_sign(k, mode, CTX_REQ, sizeof(CTX_REQ) - 1, g_msg, sizeof g_msg, g_sig, sizeof g_sig);
    printf("{\"type\":\"size\",\"alg\":\"%s\",\"public_key\":%zu,\"signature\":%zu}\n", label, pub_len(k), siglen);
    snprintf(n, sizeof n, "%s|keygen", label);
    TIME_N(n, n_keygen, WARM(n_keygen), EVP_PKEY *tmp = NULL, tmp = keygen(alg); EVP_PKEY_free(tmp));
    snprintf(n, sizeof n, "%s|sign", label);
    TIME_N(n, n_sign, WARM(n_sign), , siglen = do_sign(k, mode, CTX_REQ, sizeof(CTX_REQ) - 1, g_msg, sizeof g_msg, g_sig, sizeof g_sig));
    siglen = do_sign(k, mode, CTX_REQ, sizeof(CTX_REQ) - 1, g_msg, sizeof g_msg, g_sig, sizeof g_sig);
    snprintf(n, sizeof n, "%s|verify", label);
    TIME_N(n, n_verify, WARM(n_verify), , do_verify(k, mode, CTX_REQ, sizeof(CTX_REQ) - 1, g_msg, sizeof g_msg, g_sig, siglen));
    EVP_PKEY_free(k);
}

/* ML-DSA-65 used together with a classical scheme: both signatures are made, both are checked */
static void bench_sig_pair(const char *classical, const char *label, int mode) {
    char n[64];
    size_t a, b;
    EVP_PKEY *k1 = keygen("ML-DSA-65"), *k2 = keygen(classical);
    a = do_sign(k1, S_PQ, CTX_REQ, sizeof(CTX_REQ) - 1, g_msg, sizeof g_msg, g_sig, SIGMAX);
    b = do_sign(k2, mode, CTX_REQ, sizeof(CTX_REQ) - 1, g_msg, sizeof g_msg, g_sig + SIGMAX, SIGMAX);
    printf("{\"type\":\"size\",\"alg\":\"%s\",\"public_key\":%zu,\"signature\":%zu}\n", label, pub_len(k1) + pub_len(k2), a + b);
    snprintf(n, sizeof n, "%s|sign", label);
    TIME(n, , a = do_sign(k1, S_PQ, CTX_REQ, sizeof(CTX_REQ) - 1, g_msg, sizeof g_msg, g_sig, SIGMAX);
              b = do_sign(k2, mode, CTX_REQ, sizeof(CTX_REQ) - 1, g_msg, sizeof g_msg, g_sig + SIGMAX, SIGMAX));
    snprintf(n, sizeof n, "%s|verify", label);
    TIME(n, , do_verify(k1, S_PQ, CTX_REQ, sizeof(CTX_REQ) - 1, g_msg, sizeof g_msg, g_sig, a);
              do_verify(k2, mode, CTX_REQ, sizeof(CTX_REQ) - 1, g_msg, sizeof g_msg, g_sig + SIGMAX, b));
    EVP_PKEY_free(k1); EVP_PKEY_free(k2);
}

static void suite_keys(suite_t *s) {
    const char *sig = s->kind == CLASSICAL ? "P-256" : "ML-DSA-65";
    const char *kem = s->kind == CLASSICAL ? "X25519" : s->kind == PQ ? "ML-KEM-768" : "X25519MLKEM768";
    s->dsk = keygen(sig); s->msk = keygen(sig); s->dkS = keygen(kem); s->dkD = keygen(kem);
    s->dsk2 = s->kind == HYBRID ? keygen("ED25519") : NULL;
    s->msk2 = s->kind == HYBRID ? keygen("ED25519") : NULL;
}
static void suite_free(suite_t *s) {
    EVP_PKEY_free(s->dsk); EVP_PKEY_free(s->msk); EVP_PKEY_free(s->dkS); EVP_PKEY_free(s->dkD); EVP_PKEY_free(s->dsk2); EVP_PKEY_free(s->msk2);
}

/* the device's three protocol operations for one suite */
static void bench_suite(int kind, const char *name) {
    static unsigned char sealed[PAYLOAD + SIGMAX + 64];
    suite_t s = {kind, name, NULL, NULL, NULL, NULL, NULL, NULL};
    char n[64];
    unsigned char tag[16], req_ss[64];
    size_t req_ctlen, req_sslen;
    reply_t rep;
    suite_keys(&s);
    snprintf(n, sizeof n, "%s|attest", s.name);
    TIME(n, req_ctlen = sizeof g_ct, attest(&s, g_ct, &req_ctlen, sealed, tag, req_ss, &req_sslen));
    for (int bound = 0; bound <= 1; bound++) {
        snprintf(n, sizeof n, "%s|open_reply_%s", s.name, bound ? "bound" : "signed");
        TIME(n, req_ctlen = sizeof g_ct; attest(&s, g_ct, &req_ctlen, sealed, tag, req_ss, &req_sslen); make_reply(&s, bound, req_ss, req_sslen, g_ct, req_ctlen, &rep),
             open_reply(&s, bound, req_ss, req_sslen, g_ct, req_ctlen, &rep));
    }
    suite_free(&s);
}

/* ---------------------------------------------------------------- a whole TLS 1.3 handshake */
static X509 *make_cert(const char *cn, EVP_PKEY *subject, X509 *issuer, EVP_PKEY *issuer_key, int ca, int pq) {
    X509 *c = X509_new();
    X509_NAME *n = X509_NAME_new();
    X509_set_version(c, 2);
    ASN1_INTEGER_set(X509_get_serialNumber(c), ca ? 1 + (issuer != NULL) : 3);
    X509_gmtime_adj(X509_getm_notBefore(c), -3600);
    X509_gmtime_adj(X509_getm_notAfter(c), 30L * 86400);
    X509_set_pubkey(c, subject);
    X509_NAME_add_entry_by_txt(n, "CN", MBSTRING_ASC, (const unsigned char *)cn, -1, -1, 0);
    X509_set_subject_name(c, n);
    X509_set_issuer_name(c, issuer ? X509_get_subject_name(issuer) : n);
    X509_NAME_free(n);
    if (ca) {
        X509_EXTENSION *e = X509V3_EXT_conf_nid(NULL, NULL, NID_basic_constraints, "critical,CA:TRUE");
        if (!e) DIE("basic constraints");
        X509_add_ext(c, e, -1);
        X509_EXTENSION_free(e);
    }
    CHECK(X509_sign(c, issuer_key, pq ? NULL : EVP_sha256()), "X509_sign");
    return c;
}

static int tls_once(SSL_CTX *cc, SSL_CTX *sc, uint64_t *t_client, uint64_t *t_server, uint64_t *up, uint64_t *down) {
    SSL *c = SSL_new(cc), *s = SSL_new(sc);
    BIO *c2s = BIO_new(BIO_s_mem()), *s2c = BIO_new(BIO_s_mem());
    int cd = 0, sd = 0, ok = 1;
    BIO_up_ref(c2s);
    BIO_up_ref(s2c);
    SSL_set_bio(c, s2c, c2s);
    SSL_set_bio(s, c2s, s2c);
    SSL_set_connect_state(c);
    SSL_set_accept_state(s);
    *t_client = *t_server = 0;
    for (int turn = 0; turn < 20 && ok && !(cd && sd); turn++) {
        if (!cd) {
            uint64_t t0 = now_ns();
            int r = SSL_do_handshake(c);
            *t_client += now_ns() - t0;
            if (r == 1) cd = 1; else if (SSL_get_error(c, r) != SSL_ERROR_WANT_READ) ok = 0;
        }
        if (ok && !sd) {
            uint64_t t0 = now_ns();
            int r = SSL_do_handshake(s);
            *t_server += now_ns() - t0;
            if (r == 1) sd = 1; else if (SSL_get_error(s, r) != SSL_ERROR_WANT_READ) ok = 0;
        }
    }
    ok = ok && cd && sd && SSL_get_verify_result(c) == X509_V_OK;
    *up = BIO_number_written(c2s);
    *down = BIO_number_written(s2c);
    SSL_free(c);
    SSL_free(s);
    return ok;
}

/* group: the key exchange; sig: the algorithm of all three certificates */
static void bench_tls(const char *group, const char *sig, const char *label, int count) {
    int pq = strcmp(sig, "P-256") != 0;
    char n[96];
    uint64_t *tc = malloc(sizeof(uint64_t) * count), *ts = malloc(sizeof(uint64_t) * count), up = 0, down = 0, a, b;
    EVP_PKEY *root_k = keygen(sig), *mid_k = keygen(sig), *leaf_k = keygen(sig);
    X509 *root = make_cert("PocketLattice test root", root_k, NULL, root_k, 1, pq);
    X509 *mid = make_cert("PocketLattice test intermediate", mid_k, root, root_k, 1, pq);
    X509 *leaf = make_cert("pocketlattice.test", leaf_k, mid, mid_k, 0, pq);
    SSL_CTX *cc = SSL_CTX_new(TLS_client_method()), *sc = SSL_CTX_new(TLS_server_method());
    int ok = cc && sc
        && SSL_CTX_set_min_proto_version(cc, TLS1_3_VERSION) && SSL_CTX_set_min_proto_version(sc, TLS1_3_VERSION)
        && SSL_CTX_set1_groups_list(cc, group) && SSL_CTX_set1_groups_list(sc, group)
        && SSL_CTX_use_certificate(sc, leaf) && SSL_CTX_use_PrivateKey(sc, leaf_k) && SSL_CTX_add1_chain_cert(sc, mid)
        && X509_STORE_add_cert(SSL_CTX_get_cert_store(cc), root);
    if (ok) {
        SSL_CTX_set_verify(cc, SSL_VERIFY_PEER, NULL);
        SSL_CTX_set_num_tickets(sc, 0); /* count the handshake only, not the session tickets after it */
        for (int i = 0; i < 3 && ok; i++) ok = tls_once(cc, sc, &a, &b, &up, &down);
        for (int i = 0; i < count && ok; i++) ok = tls_once(cc, sc, &tc[i], &ts[i], &up, &down);
    }
    if (!ok) {
        ERR_clear_error();
        printf("{\"type\":\"skip\",\"name\":\"%s\",\"reason\":\"this OpenSSL could not complete the handshake\"}\n", label);
        fflush(stdout);
    } else {
        printf("{\"type\":\"size\",\"alg\":\"%s\",\"client_bytes\":%llu,\"server_bytes\":%llu}\n", label, (unsigned long long)up, (unsigned long long)down);
        snprintf(n, sizeof n, "%s|handshake_client", label);
        report(n, tc, count);
        snprintf(n, sizeof n, "%s|handshake_server", label);
        report(n, ts, count);
    }
    SSL_CTX_free(cc); SSL_CTX_free(sc);
    X509_free(root); X509_free(mid); X509_free(leaf);
    EVP_PKEY_free(root_k); EVP_PKEY_free(mid_k); EVP_PKEY_free(leaf_k);
    free(tc); free(ts);
}

/* an app that is mostly idle: one attestation, a pause, one attestation, ... */
static void bench_sparse(int kind, const char *name, int count, long gap_ms) {
    static unsigned char sealed[PAYLOAD + SIGMAX + 64];
    suite_t s = {kind, name, NULL, NULL, NULL, NULL, NULL, NULL};
    char n[64];
    unsigned char tag[16], req_ss[64];
    size_t req_ctlen, req_sslen;
    struct timespec nap = {gap_ms / 1000, (gap_ms % 1000) * 1000000L};
    uint64_t *ns = malloc(sizeof(uint64_t) * count);
    suite_keys(&s);
    for (int i = 0; i < count; i++) {
        nanosleep(&nap, NULL);
        req_ctlen = sizeof g_ct;
        uint64_t t0 = now_ns();
        attest(&s, g_ct, &req_ctlen, sealed, tag, req_ss, &req_sslen);
        ns[i] = now_ns() - t0;
    }
    snprintf(n, sizeof n, "%s|attest_sparse", name);
    report(n, ns, count);
    free(ns);
    suite_free(&s);
}

/* ---------------------------------------------------------------- sustained load */
static long read_long(const char *path) {
    FILE *f = fopen(path, "r");
    long v;
    if (!f) return LONG_MIN;
    int ok = fscanf(f, "%ld", &v);
    fclose(f);
    return ok == 1 ? v : LONG_MIN;
}

/* the hottest plausible reading among the thermal zones, in thousandths of a degree */
static long zone_max(void) {
    long best = LONG_MIN;
    char p[96];
    for (int i = 0; i < 80; i++) {
        snprintf(p, sizeof p, "/sys/class/thermal/thermal_zone%d/temp", i);
        long v = read_long(p);
        if (v > 1000 && v < 150000 && v > best) best = v;
    }
    return best;
}

static void field(const char *key, long v) {
    if (v == LONG_MIN) printf(",\"%s\":null", key); else printf(",\"%s\":%ld", key, v);
}

static void sustain_line(const char *phase, double t_s, int calls, uint64_t *ns) {
    char p[96];
    int cpu = sched_getcpu();
    printf("{\"type\":\"sustain\",\"phase\":\"%s\",\"t_s\":%.1f,\"calls\":%d", phase, t_s, calls);
    if (calls > 0) {
        qsort(ns, calls, sizeof(uint64_t), cmp_u64);
        printf(",\"median_us\":%.2f,\"p99_us\":%.2f", ns[(int)(0.5 * (calls - 1))] / 1000.0, ns[(int)(0.99 * (calls - 1))] / 1000.0);
    }
    printf(",\"cpu\":%d", cpu);
    snprintf(p, sizeof p, "/sys/devices/system/cpu/cpu%d/cpufreq/scaling_cur_freq", cpu < 0 ? 0 : cpu);
    field("cpu_khz", read_long(p));
    field("zone_max_mc", zone_max());
    field("battery_temp_dc", read_long("/sys/class/power_supply/battery/temp"));
    field("battery_ua", read_long("/sys/class/power_supply/battery/current_now"));
    field("battery_uv", read_long("/sys/class/power_supply/battery/voltage_now"));
    printf("}\n");
    fflush(stdout);
}

static void sustain(int load_s) {
    enum { WINDOW = 2, IDLE = 10, CAP = 1 << 16 };
    static unsigned char sealed[PAYLOAD + SIGMAX + 64];
    suite_t s = {PQ, "pq-768-65", NULL, NULL, NULL, NULL, NULL, NULL};
    unsigned char tag[16], req_ss[64];
    size_t req_ctlen, req_sslen;
    uint64_t *ns = malloc(sizeof(uint64_t) * CAP);
    struct timespec nap = {WINDOW, 0};
    suite_keys(&s);
    printf("{\"type\":\"sustain_start\",\"name\":\"pq-768-65|attest\",\"idle_s\":%d,\"load_s\":%d,\"rest_s\":%d,\"window_s\":%d}\n", IDLE, load_s, IDLE, WINDOW);
    fflush(stdout);
    uint64_t t0 = now_ns();
    for (int i = 0; i < IDLE / WINDOW; i++) { nanosleep(&nap, NULL); sustain_line("idle", (now_ns() - t0) / 1e9, 0, ns); }
    uint64_t end = now_ns() + (uint64_t)load_s * 1000000000ull;
    while (now_ns() < end) {
        uint64_t w = now_ns();
        int calls = 0;
        while (now_ns() - w < (uint64_t)WINDOW * 1000000000ull) {
            req_ctlen = sizeof g_ct;
            uint64_t a = now_ns();
            attest(&s, g_ct, &req_ctlen, sealed, tag, req_ss, &req_sslen);
            if (calls < CAP) ns[calls] = now_ns() - a;
            calls++;
        }
        sustain_line("load", (now_ns() - t0) / 1e9, calls < CAP ? calls : CAP, ns);
    }
    for (int i = 0; i < IDLE / WINDOW; i++) { nanosleep(&nap, NULL); sustain_line("rest", (now_ns() - t0) / 1e9, 0, ns); }
    suite_free(&s);
    free(ns);
}

/* ---------------------------------------------------------------- main */
int main(int argc, char **argv) {
    if (argc > 1) ITER = atoi(argv[1]);
    if (ITER < 10) ITER = 10;
    if (ITER > 5000) ITER = 5000;
    char label[64] = "", sets[96] = "core";
    for (int a = 2; a <= 3 && a < argc; a++) { /* keep only characters that are safe inside a JSON string */
        char *dst = a == 2 ? label : sets;
        size_t cap = a == 2 ? sizeof label : sizeof sets, j = 0;
        for (const char *c = argv[a]; *c && j < cap - 1; c++)
            if ((*c >= 'a' && *c <= 'z') || (*c >= 'A' && *c <= 'Z') || (*c >= '0' && *c <= '9') || *c == '-' || *c == '_' || *c == '.' || (a == 3 && (*c == ',' || *c == ':'))) dst[j++] = *c;
        dst[j] = 0;
    }
    SETS = sets;
    RAND_bytes(payload, PAYLOAD);
    RAND_bytes(hdr, sizeof hdr);
    RAND_bytes(g_msg, sizeof g_msg);

    /* how fine the clock is, and what reading it costs: both bound what a single timing can mean */
    struct timespec res;
    clock_getres(CLOCK_MONOTONIC, &res);
    uint64_t gaps[1001];
    for (int i = 0; i < 1001; i++) { uint64_t a = now_ns(); gaps[i] = now_ns() - a; }
    qsort(gaps, 1001, sizeof(uint64_t), cmp_u64);
    /* which processor extensions OpenSSL found and uses, in its own notation */
    char caps[96] = "";
    const char *info = OPENSSL_info(OPENSSL_INFO_CPU_SETTINGS);
    for (size_t j = 0; info && *info && j < sizeof caps - 1; info++)
        if ((*info >= 'a' && *info <= 'z') || (*info >= 'A' && *info <= 'Z') || (*info >= '0' && *info <= '9') || strchr("_=:~-.", *info)) caps[j++] = *info, caps[j] = 0;

    printf("{\"type\":\"start\",\"label\":\"%s\",\"openssl\":\"%s\",\"iterations\":%d,\"body_bytes\":%d,\"sets\":\"%s\","
           "\"cpu_settings\":\"%s\",\"clock_res_ns\":%ld,\"timer_overhead_ns\":%llu}\n", label,
           OpenSSL_version(OPENSSL_VERSION), ITER, BODY, sets, caps, (long)res.tv_nsec, (unsigned long long)gaps[500]);
    fflush(stdout);

    if (has_set("core")) {
        bench_kem("ML-KEM-768", 0);
        bench_kem("X25519", 1);
        bench_sig("ML-DSA-65", "ML-DSA-65", S_PQ, ITER, ITER, ITER);
        bench_sig("P-256", "ECDSA-P256", S_ECDSA, ITER, ITER, ITER);
        {
            unsigned char key[32], iv[12], pt[4096], out[4096], tag[16];
            RAND_bytes(key, 32); RAND_bytes(iv, 12); RAND_bytes(pt, sizeof pt);
            TIME("AES-256-GCM/4096B|seal", , gcm_seal(key, iv, hdr, sizeof hdr, pt, 4096, out, tag));
            TIME("HKDF-SHA256|derive", , hkdf(key, 32, pt, 1150, g_ss));
        }
        bench_suite(PQ, "pq-768-65");
        bench_suite(CLASSICAL, "classical");
    }
    if (has_set("params")) {
        bench_kem("ML-KEM-512", 0);
        bench_kem("ML-KEM-1024", 0);
        bench_sig("ML-DSA-44", "ML-DSA-44", S_PQ, ITER, ITER, ITER);
        bench_sig("ML-DSA-87", "ML-DSA-87", S_PQ, ITER, ITER, ITER);
        bench_sig("ED25519", "Ed25519", S_ED, ITER, ITER, ITER);
        {
            unsigned char data[1024], out[64];
            size_t len;
            RAND_bytes(data, sizeof data);
            TIME("SHA-256/1024B|hash", , CHECK(EVP_Q_digest(NULL, "SHA256", NULL, data, sizeof data, out, &len), "sha256"));
            TIME("SHA3-256/1024B|hash", , CHECK(EVP_Q_digest(NULL, "SHA3-256", NULL, data, sizeof data, out, &len), "sha3"));
        }
    }
    if (has_set("hybrid")) {
        if (available("X25519MLKEM768")) {
            bench_kem("X25519MLKEM768", 0);
            bench_suite(HYBRID, "hybrid");
        }
        bench_sig_pair("ED25519", "ML-DSA-65+Ed25519", S_ED);
        bench_sig_pair("P-256", "ML-DSA-65+ECDSA-P256", S_ECDSA);
    }
    if (has_set("slh")) {
        if (available("SLH-DSA-SHA2-128f")) bench_sig("SLH-DSA-SHA2-128f", "SLH-DSA-SHA2-128f", S_PQ, AT_MOST(20), AT_MOST(20), AT_MOST(50));
        if (available("SLH-DSA-SHA2-128s")) bench_sig("SLH-DSA-SHA2-128s", "SLH-DSA-SHA2-128s", S_PQ, AT_MOST(10), AT_MOST(5), AT_MOST(50));
    }
    if (has_set("tls")) {
        int n = AT_MOST(100);
        bench_tls("X25519", "P-256", "TLS1.3/X25519/ECDSA-P256", n);
        bench_tls("X25519MLKEM768", "P-256", "TLS1.3/X25519MLKEM768/ECDSA-P256", n);
        bench_tls("X25519MLKEM768", "ML-DSA-44", "TLS1.3/X25519MLKEM768/ML-DSA-44", n);
        bench_tls("X25519MLKEM768", "ML-DSA-65", "TLS1.3/X25519MLKEM768/ML-DSA-65", n);
        bench_tls("MLKEM768", "ML-DSA-65", "TLS1.3/MLKEM768/ML-DSA-65", n);
        bench_tls("MLKEM1024", "ML-DSA-87", "TLS1.3/MLKEM1024/ML-DSA-87", n);
    }
    if (has_set("sparse")) {
        bench_sparse(PQ, "pq-768-65", AT_MOST(40), 250);
        bench_sparse(CLASSICAL, "classical", AT_MOST(40), 250);
    }
    if (has_set("sustain")) {
        const char *p = strstr(sets, "sustain:");
        int seconds = p ? atoi(p + 8) : 60;
        sustain(seconds < 10 ? 10 : seconds > 600 ? 600 : seconds);
    }
    struct rusage use;
    getrusage(RUSAGE_SELF, &use);
    printf("{\"type\":\"end\",\"ops\":%d,\"max_rss_kb\":%ld}\n", n_ops, (long)use.ru_maxrss);
    return 0;
}
